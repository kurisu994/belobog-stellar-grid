/// 资源管理模块
///
/// 提供 RAII 风格的资源管理，确保 Web 资源的正确释放
#[cfg(target_arch = "wasm32")]
use web_sys::Url;

/// RAII 风格的 URL 资源管理器
///
/// 确保在对象销毁时自动释放 Blob URL 资源；可通过 `disarm` 将所有权移交给延迟释放器。
pub struct UrlGuard {
    url: Option<String>,
}

impl UrlGuard {
    /// 创建新的 URL 资源管理器
    ///
    /// # 参数
    /// * `url` - 需要管理的 URL 字符串
    ///
    /// # 返回值
    /// 返回 UrlGuard 实例
    pub fn new(url: &str) -> Self {
        Self {
            url: Some(url.to_string()),
        }
    }

    /// 解除自动释放并取出内部 URL（仅在成功移交给延迟释放器时调用）
    pub(crate) fn disarm(mut self) -> String {
        self.url.take().unwrap_or_default()
    }
}

impl Drop for UrlGuard {
    fn drop(&mut self) {
        let Some(ref url) = self.url else {
            return;
        };

        // 仅在 WASM 环境中释放 URL 资源
        #[cfg(target_arch = "wasm32")]
        {
            if let Err(e) = Url::revoke_object_url(url) {
                web_sys::console::error_1(&wasm_bindgen::JsValue::from_str(&format!(
                    "释放 URL 资源失败: {:?}",
                    e
                )));
            }
        }

        // 在非 WASM 环境（测试环境）中，仅消费引用跳过真实浏览器 API 调用
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = url;
        }
    }
}

/// 延迟释放 Blob URL
///
/// 通过 `setTimeout(10000)` 延迟调用 `Url::revoke_object_url`，
/// 使用 `Closure::once_into_js` 避免闭包永久泄漏；
/// 若 `setTimeout` 注册失败则立即同步释放 URL，杜绝资源泄漏。
///
/// # 参数
/// * `window` - 浏览器 window 对象
/// * `url` - 需要释放的 Blob URL
#[cfg(target_arch = "wasm32")]
pub(crate) fn schedule_url_revoke(window: &web_sys::Window, url: String) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    let url_for_closure = url.clone();
    let callback = Closure::once_into_js(move || {
        let _ = Url::revoke_object_url(&url_for_closure);
    });

    // 10 秒后释放 URL，足以让浏览器完成下载初始化；失败则立即同步释放
    if window
        .set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), 10_000)
        .is_err()
    {
        let _ = Url::revoke_object_url(&url);
    }
}

/// 非 WASM 环境占位（测试用）
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn schedule_url_revoke(_window: &web_sys::Window, _url: String) {
    // 测试环境：无需释放 URL
}

/// 从 Blob 片段数组创建文件并触发浏览器下载
///
/// 统一 CSV/XLSX/分片下载路径：
/// 先校验文件名 → 创建 Blob 与 Object URL（装入 UrlGuard 保护异常路径）→ 点击下载 → 移交延迟释放。
pub(crate) fn trigger_blob_download(
    blob_parts: &js_sys::Array,
    mime_type: &str,
    filename: Option<String>,
    default_name: &str,
    extension: &str,
) -> Result<(), wasm_bindgen::JsValue> {
    use crate::validation::validate_download_filename_js;
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    // 先校验文件名，避免非法路径泄漏已创建的 URL
    let final_filename =
        validate_download_filename_js(filename.as_deref(), default_name, extension)?;

    let window =
        web_sys::window().ok_or_else(|| wasm_bindgen::JsValue::from_str("无法获取 window 对象"))?;
    let document = window
        .document()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("无法获取 document 对象"))?;

    let bag = BlobPropertyBag::new();
    bag.set_type(mime_type);
    let blob = Blob::new_with_u8_array_sequence_and_options(blob_parts, &bag)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("创建 Blob 对象失败: {:?}", e)))?;

    let url = Url::create_object_url_with_blob(&blob)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("创建下载链接失败: {:?}", e)))?;

    // 立即装入 RAII 守卫，确保后续任一步骤返回 Err 时自动 revoke_object_url
    let url_guard = UrlGuard::new(&url);

    let anchor = document
        .create_element("a")
        .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("创建下载链接元素失败: {:?}", e)))?;
    let anchor = anchor
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|_| wasm_bindgen::JsValue::from_str("创建的元素不是有效的锚点元素"))?;

    anchor.set_href(&url);
    anchor.set_download(&final_filename);
    anchor.click();

    // 下载已触发，解除同步守卫并移交延迟释放器
    schedule_url_revoke(&window, url_guard.disarm());
    Ok(())
}

/// 从完整字节缓冲触发下载（单段 Blob）
pub(crate) fn trigger_bytes_download(
    data: &[u8],
    mime_type: &str,
    filename: Option<String>,
    default_name: &str,
    extension: &str,
) -> Result<(), wasm_bindgen::JsValue> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(data));
    trigger_blob_download(&parts, mime_type, filename, default_name, extension)
}
