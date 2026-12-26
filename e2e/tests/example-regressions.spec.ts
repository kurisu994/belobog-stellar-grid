import { test, expect } from '@playwright/test';
import { readDownload, readXlsxEntry, rewriteXlsxEntry } from './helpers/download';

test.describe('示例导出回归', () => {
  for (const rowCount of [10, 50000]) {
    test(`虚拟滚动页面导出完整 ${rowCount} 行 CSV`, async ({ page }) => {
      const errors: string[] = [];
      page.on('pageerror', (error) => errors.push(error.message));
      await page.goto('/examples/virtual-scroll-export.html', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('#render-mode')).toHaveText('虚拟');
      await expect(page.locator('#loading-overlay')).not.toHaveClass(/show/);

      if (rowCount === 10) {
        await page.locator('#row-input').fill(String(rowCount));
        await page.getByRole('button', { name: '重新生成' }).click();
        await expect(page.locator('#render-mode')).toHaveText('直接');
        await expect(page.locator('#table-body tr')).toHaveCount(rowCount);
      } else {
        // 滚动到末尾，确保导出的不是当前可见 DOM 片段。
        expect(await page.locator('#table-body tr').count()).toBeLessThan(rowCount);
        await page.locator('#tbody-container').evaluate((element) => {
          element.scrollTop = element.scrollHeight;
        });
        await expect(page.locator('#table-body tr').last().locator('td').first()).toHaveText('P50000');
      }

      const downloadPromise = page.waitForEvent('download');
      await page.locator('#export-btn').click();
      const download = await downloadPromise;
      expect(download.suggestedFilename()).toMatch(/^虚拟滚动数据_\d{4}-\d{2}-\d{2}\.csv$/);
      const lines = (await readDownload(download)).toString('utf8').trimEnd().split(/\r?\n/);
      expect(lines[0]).toBe('ID,产品名称,类别,价格,库存,销量');
      expect(lines).toHaveLength(rowCount + 1);
      // 数据生成器的 ID 连续，逐行验证可发现缺行、重复行和虚拟窗口截断。
      expect(lines.slice(1).every((line, index) => {
        const id = `P${String(index + 1).padStart(4, '0')}`;
        return line.startsWith(`${id},`) && line.split(',').length === 6;
      })).toBe(true);
      expect(errors).toHaveLength(0);
    });
  }

  test('高级特性使用公开 API 导出真实 CSV 内容', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    await page.goto('/examples/advanced-features.html', { waitUntil: 'domcontentloaded' });
    await page.locator('#custom-filename').fill('销售报表_风堇');
    const downloadPromise = page.waitForEvent('download');
    await page.getByRole('button', { name: '导出', exact: true }).click();
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toBe('销售报表_风堇.csv');
    const lines = (await readDownload(download)).toString('utf8').trimEnd().split(/\r?\n/);
    expect(lines).toEqual([
      '月份,销售额,增长率',
      '1月,"¥120,000",\'+15%',
      '2月,"¥135,000",\'+12.5%',
      '3月,"¥142,000",\'+5.2%',
    ]);
    await expect(page.locator('#message-1')).toContainText('导出成功');
    expect(errors).toHaveLength(0);
  });

  test('文件名验证将恶意输入作为纯文本展示', async ({ page }) => {
    const dialogs: string[] = [];
    page.on('dialog', async (dialog) => {
      dialogs.push(dialog.message());
      await dialog.dismiss();
    });
    await page.goto('/examples/advanced-features.html', { waitUntil: 'domcontentloaded' });
    const filename = '<img src=x onerror=alert(1)>风堇';
    await page.locator('#test-filename').fill(filename);
    await page.getByRole('button', { name: '验证文件名' }).click();
    await expect(page.locator('#validation-result strong').first()).toHaveText(`文件名: "${filename}"`);
    await expect(page.locator('#validation-result img')).toHaveCount(0);
    await expect(page.locator('#validation-result')).toContainText('验证失败');
    expect(dialogs).toHaveLength(0);
  });

  test('Excel 工作表名作为文本渲染，保留独立行列数 span', async ({ page }) => {
    const errors: string[] = [];
    const dialogs: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('dialog', async (dialog) => {
      dialogs.push(dialog.message());
      await dialog.dismiss();
    });
    await page.goto('/examples/basic-export.html', { waitUntil: 'domcontentloaded' });
    await page.waitForFunction(() => typeof Reflect.get(window, 'exportDefault') === 'function');

    // 使用真实 WASM 导出含恶意工作表名的 XLSX，再走文件上传与解析的完整路径。
    const sheetNames = ['普通工作表_风堇', '<img src=x onerror=alert(1)>'];
    const downloadPromise = page.waitForEvent('download');
    await page.evaluate(async (names) => {
      const moduleUrl = '/pkg/belobog_stellar_grid.js';
      const { export_tables_xlsx } = await import(moduleUrl);
      export_tables_xlsx(names.map((sheetName) => ({ tableId: 'employees-table', sheetName })), '工作表名回归.xlsx');
    }, sheetNames);
    const archive = await readDownload(await downloadPromise);

    await page.goto('/examples/excel-preview.html', { waitUntil: 'domcontentloaded' });
    await page.locator('#file-input').setInputFiles({
      name: '工作表名回归.xlsx',
      mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
      buffer: archive,
    });
    const tabs = page.locator('#sheet-tabs .sheet-tab');
    await expect(tabs).toHaveCount(sheetNames.length);
    for (const [index, name] of sheetNames.entries()) {
      await expect(tabs.nth(index)).toHaveText(`${name} (6行×5列)`);
      await expect(tabs.nth(index).locator('span.row-count')).toHaveText('(6行×5列)');
    }
    await expect(page.locator('#sheet-tabs img, #sheet-tabs script')).toHaveCount(0);
    await tabs.nth(1).click();
    await expect(page.locator('#html-preview')).toContainText('孙七');
    await expect(page.locator('#error-box')).not.toHaveClass(/show/);
    expect(dialogs).toHaveLength(0);
    expect(errors).toHaveLength(0);
  });

  test('流式导出页面按分块导出完整 CSV 内容与行数', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));

    await page.goto('/examples/streaming-export.html', { waitUntil: 'domcontentloaded' });
    await expect(page.locator('#log')).toContainText('WASM 模块初始化成功');

    await page.locator('#row-count-input').fill('250');
    await page.locator('#chunk-size-input').fill('100');
    await page.locator('#format-select').selectOption('csv');

    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-streaming').click();
    const download = await downloadPromise;

    expect(download.suggestedFilename()).toBe('streaming_csv_250.csv');
    const lines = (await readDownload(download)).toString('utf8').trimEnd().split(/\r?\n/);
    expect(lines[0]).toBe('ID,产品名称,类别,价格 (¥),库存,销量,城市,评分');
    expect(lines).toHaveLength(251);
    expect(lines[1]).toMatch(/^1,产品-000001,/);
    expect(lines[250]).toMatch(/^250,产品-000250,/);
    await expect(page.locator('#chunk-count')).toHaveText('3');
    await expect(page.locator('#log')).toContainText('流式导出完成');
    expect(errors).toHaveLength(0);
  });

  test('Web Worker 导出页面在后台线程生成有效 XLSX 文件', async ({ page }) => {
    const errors: string[] = [];
    const consoleLogs: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (msg) => consoleLogs.push(msg.text()));

    await page.goto('/examples/worker-export.html', { waitUntil: 'domcontentloaded' });
    await expect.poll(() => consoleLogs.some((log) => log.includes('WebAssembly 已初始化'))).toBe(true);
    await page.waitForFunction(() => typeof Reflect.get(window, 'workerExport') === 'function');

    await page.locator('#row-count').fill('200');
    const downloadPromise = page.waitForEvent('download');
    await page.locator('#btn-worker').click();
    const download = await downloadPromise;

    expect(download.suggestedFilename()).toBe('worker_200行.xlsx');
    const archive = await readDownload(download);
    const sheetXml = readXlsxEntry(archive, 'xl/worksheets/sheet1.xml');
    expect(sheetXml.match(/<row\b/g)).toHaveLength(201);
    const sharedStrings = readXlsxEntry(archive, 'xl/sharedStrings.xml');
    expect(sharedStrings).toContain('用户名');
    expect(sharedStrings).toContain('用户_1');
    expect(sharedStrings).toContain('用户_200');

    await expect(page.locator('#status')).toContainText('Worker 导出完成');
    await expect(page.locator('#btn-worker')).toBeEnabled();
    expect(errors).toHaveLength(0);
  });

  test('进度条导出页面支持分批 CSV/XLSX 并在 XLSX 失败后正确恢复按钮状态', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));

    await page.goto('/examples/progress-export.html', { waitUntil: 'domcontentloaded' });
    await expect(page.locator('#loading-overlay')).not.toHaveClass(/show/, { timeout: 20000 });
    await expect(page.locator('#row-count')).toHaveText('10,000');
    await expect(page.locator('#export-btn')).toBeEnabled();
    await expect(page.locator('#export-xlsx-btn')).toBeEnabled();

    // 1. 分批 CSV 导出校验
    const csvDownloadPromise = page.waitForEvent('download');
    await page.locator('#export-btn').click();
    const csvDownload = await csvDownloadPromise;
    expect(csvDownload.suggestedFilename()).toMatch(/^产品数据_\d{4}-\d{2}-\d{2}\.csv$/);
    const csvLines = (await readDownload(csvDownload)).toString('utf8').trimEnd().split(/\r?\n/);
    expect(csvLines[0]).toBe('ID,产品名称,类别,价格,库存,销量');
    expect(csvLines).toHaveLength(10001);
    await expect(page.locator('#export-btn')).toBeEnabled({ timeout: 5000 });

    // 2. 分批 XLSX 导出校验
    const xlsxDownloadPromise = page.waitForEvent('download');
    await page.locator('#export-xlsx-btn').click();
    const xlsxDownload = await xlsxDownloadPromise;
    expect(xlsxDownload.suggestedFilename()).toMatch(/^产品数据_\d{4}-\d{2}-\d{2}\.xlsx$/);
    const archive = await readDownload(xlsxDownload);
    const sheetXml = readXlsxEntry(archive, 'xl/worksheets/sheet1.xml');
    expect(sheetXml.match(/<row\b/g)).toHaveLength(10001);
    await expect(page.locator('#export-xlsx-btn')).toBeEnabled({ timeout: 5000 });

    // 3. 模拟 XLSX 分批导出失败：确认 #export-xlsx-btn 不会被锁死且两按钮文案不串位
    await page.evaluate(() => {
      document.getElementById('table-body')?.setAttribute('id', 'table-body-missing');
    });
    await page.locator('#export-xlsx-btn').click();
    await expect(page.locator('#log')).toContainText('导出失败');
    await expect(page.locator('#export-xlsx-btn')).toBeEnabled();
    await expect(page.locator('#export-xlsx-btn')).toHaveText('📗 导出 Excel（分批异步）');
    await expect(page.locator('#export-btn')).toHaveText('🚀 导出 CSV（分批异步）');
    expect(errors).toHaveLength(0);
  });

  test('Excel 预览默认隐藏工作表不曝光并支持 JSON 视图与 maxRows/trimEmpty', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));

    // 利用多表页面上的两个不同内容表格生成真实双 Sheet XLSX
    await page.goto('/examples/multi-sheet-export.html', { waitUntil: 'domcontentloaded' });
    await page.waitForFunction(() => typeof Reflect.get(window, 'exportSync') === 'function');

    const downloadPromise = page.waitForEvent('download');
    await page.evaluate(async () => {
      const moduleUrl = '/pkg/belobog_stellar_grid.js';
      const { default: init, export_tables_xlsx } = await import(moduleUrl);
      await init();
      export_tables_xlsx(
        [
          { tableId: 'orders-table', sheetName: '秘密隐藏表', excludeHidden: true },
          { tableId: 'inventory-table', sheetName: '公开可见表' },
        ],
        '隐藏表回归.xlsx',
      );
    });
    const rawArchive = await readDownload(await downloadPromise);

    // 将第 1 个工作表（index=0）标记为 hidden，验证默认过滤与真实 sheet.index 传递
    const hiddenFirstArchive = rewriteXlsxEntry(rawArchive, 'xl/workbook.xml', (xml) => {
      const updated = xml.replace('<sheet name="秘密隐藏表"', '<sheet name="秘密隐藏表" state="hidden"');
      if (updated === xml) throw new Error('未在 xl/workbook.xml 中匹配到 秘密隐藏表');
      return updated;
    });

    await page.goto('/examples/excel-preview.html', { waitUntil: 'domcontentloaded' });
    await page.locator('#file-input').setInputFiles({
      name: '隐藏表回归.xlsx',
      mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
      buffer: hiddenFirstArchive,
    });

    // 默认关闭“显示隐藏工作表”：只展示公开可见表，不曝光隐藏表内容
    const tabs = page.locator('#sheet-tabs .sheet-tab');
    await expect(tabs).toHaveCount(1);
    await expect(tabs.first()).toContainText('公开可见表');
    await expect(page.locator('#html-preview')).toContainText('MacBook Pro');
    await expect(page.locator('#html-preview')).not.toContainText('ORD-001');

    // 切换 JSON 视图并验证 maxRows 截断与真实 ParsedWorkbook 结构
    await page.locator('#btn-json').click();
    await expect(page.locator('#json-preview')).toHaveClass(/show/);
    const fullJson = JSON.parse(await page.locator('#json-content').innerText());
    expect(fullJson.sheets).toHaveLength(1);
    expect(fullJson.sheets[0].name).toBe('公开可见表');
    expect(Array.isArray(fullJson.sheets[0].mergedCells)).toBe(true);
    expect(Array.isArray(fullJson.sheets[0].colWidths)).toBe(true);

    await page.locator('#max-rows').fill('2');
    await page.locator('#max-rows').dispatchEvent('change');
    await expect.poll(async () => {
      const parsed = JSON.parse(await page.locator('#json-content').innerText());
      return parsed.sheets?.[0]?.rows?.length;
    }).toBe(2);
    const truncatedJson = JSON.parse(await page.locator('#json-content').innerText());
    expect(truncatedJson.sheets[0].truncated).toBe(true);

    // 开启“显示隐藏工作表”开关后，两个标签均可见并可切至隐藏表
    await page.locator('#max-rows').fill('1000');
    await page.locator('#max-rows').dispatchEvent('change');
    const hiddenSwitch = page.locator('label.switch:has(#show-hidden-sheets)');
    await hiddenSwitch.click();
    await expect(page.locator('#show-hidden-sheets')).toBeChecked();
    await expect(tabs).toHaveCount(2);
    await tabs.first().click();
    await expect.poll(async () => {
      const parsed = JSON.parse(await page.locator('#json-content').innerText());
      return parsed.sheets?.[0]?.name;
    }).toBe('秘密隐藏表');

    // 验证全隐藏工作簿在默认模式下不会硬编码 sheetIndex: 0 泄露隐藏表内容
    await hiddenSwitch.click();
    await expect(page.locator('#show-hidden-sheets')).not.toBeChecked();
    await page.locator('#btn-html').click();
    const allHiddenArchive = rewriteXlsxEntry(hiddenFirstArchive, 'xl/workbook.xml', (xml) => {
      const updated = xml.replace('<sheet name="公开可见表"', '<sheet name="公开可见表" state="hidden"');
      if (updated === xml) throw new Error('未在 xl/workbook.xml 中匹配到 公开可见表');
      return updated;
    });
    await page.locator('#file-input').setInputFiles({
      name: '全隐藏工作簿.xlsx',
      mimeType: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
      buffer: allHiddenArchive,
    });
    await expect(tabs).toHaveCount(0);
    await expect(page.locator('#html-preview')).toContainText('所有工作表均为隐藏状态');
    await expect(page.locator('#html-preview')).not.toContainText('ORD-001');
    await expect(page.locator('#html-preview')).not.toContainText('MacBook Pro');
    await expect(page.locator('#error-box')).not.toHaveClass(/show/);
    expect(errors).toHaveLength(0);
  });
});
