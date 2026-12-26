import fs from 'node:fs';
import { test, expect, type Page, type Download } from '@playwright/test';
import { readXlsxEntry } from './helpers/download';

/**
 * Excel 样式定制导出测试 (style-export.html)
 *
 * 测试 export_data() 和 export_table() 的样式导出功能：
 * - 全局样式（headerStyle / cellStyle）
 * - 列级样式（column.style / column.headerStyle / column.width）
 * - 单元格样式（{ value, style }）
 * - 三级样式叠加
 * - DOM 表格 + 样式导出
 */

let pageErrors: string[];
let consoleLogs: string[];

async function setupPage(page: Page) {
  pageErrors = [];
  consoleLogs = [];

  page.on('pageerror', (error) => {
    pageErrors.push(error.message);
  });

  page.on('console', (msg) => {
    consoleLogs.push(msg.text());
  });

  await page.goto('/examples/style-export.html', { waitUntil: 'domcontentloaded' });
  await expect(page.locator('#status')).toHaveClass(/\bready\b/);
  await page.waitForFunction(() => typeof Reflect.get(window, 'exportDomStyle') === 'function');
}

test.describe('Excel 样式定制导出', () => {
  test('WASM 模块加载成功', async ({ page }) => {
    await setupPage(page);

    const status = page.locator('#status');
    await expect(status).toContainText('WASM 模块已加载');
    expect(pageErrors).toHaveLength(0);
  });

  test('全局样式导出为 XLSX', async ({ page }) => {
    await setupPage(page);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-global-style-xlsx').click();
    const download: Download = await downloadPromise;

    expect(download.suggestedFilename()).toMatch(/\.xlsx$/);
    expect(pageErrors).toHaveLength(0);
    expect(consoleLogs.some((log) => log.includes('全局样式导出成功'))).toBeTruthy();
  });

  test('列级样式导出为 XLSX', async ({ page }) => {
    await setupPage(page);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-column-style-xlsx').click();
    const download: Download = await downloadPromise;

    expect(download.suggestedFilename()).toMatch(/\.xlsx$/);
    expect(pageErrors).toHaveLength(0);
    expect(consoleLogs.some((log) => log.includes('列级样式导出成功'))).toBeTruthy();
  });

  test('单元格样式导出为 XLSX', async ({ page }) => {
    await setupPage(page);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-cell-style-xlsx').click();
    const download: Download = await downloadPromise;

    expect(download.suggestedFilename()).toMatch(/\.xlsx$/);
    expect(pageErrors).toHaveLength(0);
    expect(consoleLogs.some((log) => log.includes('单元格样式导出成功'))).toBeTruthy();
  });

  test('三级样式叠加导出为 XLSX', async ({ page }) => {
    await setupPage(page);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-combined-style-xlsx').click();
    const download: Download = await downloadPromise;

    expect(download.suggestedFilename()).toMatch(/\.xlsx$/);
    expect(pageErrors).toHaveLength(0);
    expect(consoleLogs.some((log) => log.includes('三级样式叠加导出成功'))).toBeTruthy();
  });

  test('DOM 表格样式导出为 XLSX', async ({ page }) => {
    await setupPage(page);

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-dom-style-xlsx').click();
    const download: Download = await downloadPromise;

    expect(download.suggestedFilename()).toMatch(/\.xlsx$/);
    expect(pageErrors).toHaveLength(0);
    expect(consoleLogs.some((log) => log.includes('DOM 表格样式导出成功'))).toBeTruthy();
  });

  test('导出的 XLSX 文件包含有效样式表（xl/styles.xml）且大小合理', async ({ page }) => {
    await setupPage(page);

    // 全局样式导出 — 验证文件体积与内部样式节点
    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-global-style-xlsx').click();
    const download: Download = await downloadPromise;

    const path = await download.path();
    expect(path).toBeTruthy();

    // XLSX 文件至少有几百字节（ZIP 头 + 样式信息）
    const stats = fs.statSync(path!);
    expect(stats.size).toBeGreaterThan(500);

    // 解包校验 xl/styles.xml 确实写入了字体、填充、边框与单元格样式索引
    const archive = fs.readFileSync(path!);
    const stylesXml = readXlsxEntry(archive, 'xl/styles.xml');
    expect(stylesXml).toContain('<fonts');
    expect(stylesXml).toContain('<fills');
    expect(stylesXml).toContain('<borders');
    expect(stylesXml).toContain('<cellXfs');
    expect(stylesXml).toContain('<b/>');
    expect(stylesXml).toMatch(/4472C4/i);
    expect(stylesXml).toMatch(/FFFFFF/i);
    expect(stylesXml).toContain('horizontal="center"');

    const sheetXml = readXlsxEntry(archive, 'xl/worksheets/sheet1.xml');
    expect(sheetXml).toMatch(/<c\b[^>]*\bs="[1-9]\d*"/);
  });
});
