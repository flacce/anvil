//! Typed HTTP client and browser storage helpers for the Leptos CSR frontend.

use gloo_net::http::Request;
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url, UrlSearchParams};

#[derive(Debug, serde::Deserialize)]
struct ApiErrorBody {
    message: Option<String>,
    error: Option<String>,
}

pub fn local_get(key: &str) -> Option<String> {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(key).ok().flatten())
}

pub fn local_set(key: &str, val: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.set_item(key, val);
    }
}

pub fn local_remove(key: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = s.remove_item(key);
    }
}

pub fn query_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    let params = UrlSearchParams::new_with_str(&search).ok()?;
    params.get(name).filter(|v| !v.is_empty())
}

pub fn origin() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

pub fn download_text_file(filename: &str, content: &str) {
    let Some(win) = web_sys::window() else { return };
    let Some(doc) = win.document() else { return };
    let arr = js_sys::Array::new();
    arr.push(&wasm_bindgen::JsValue::from_str(content));
    let opts = BlobPropertyBag::new();
    opts.set_type("text/plain;charset=utf-8");
    let Ok(blob) = Blob::new_with_str_sequence_and_options(&arr, &opts) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };
    if let Ok(el) = doc.create_element("a")
        && let Ok(a) = el.dyn_into::<HtmlAnchorElement>()
    {
        a.set_href(&url);
        a.set_download(filename);
        a.click();
    }
    let _ = Url::revoke_object_url(&url);
}

pub async fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let win = web_sys::window().ok_or_else(|| "window unavailable".to_string())?;
    let promise = win.navigator().clipboard().write_text(text);
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map(|_| ())
        .map_err(|_| "复制失败，请使用下载功能".to_string())
}

fn parse_err_text(status: u16, body: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<ApiErrorBody>(body)
        && let Some(msg) = parsed.message.or(parsed.error)
    {
        return msg;
    }
    format!("HTTP {status}")
}

pub async fn get_json<T: DeserializeOwned>(path: &str, token: &str) -> Result<T, String> {
    let mut req = Request::get(path).header("Content-Type", "application/json");
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let resp = req.send().await.map_err(|e| format!("网络请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(parse_err_text(status, &text));
    }
    serde_json::from_str(&text).map_err(|e| format!("解析响应失败: {e}"))
}

pub async fn get_text(path: &str, token: &str) -> Result<String, String> {
    let mut req = Request::get(path);
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let resp = req.send().await.map_err(|e| format!("网络请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(parse_err_text(status, &text));
    }
    Ok(text)
}

#[derive(Debug, Clone)]
pub struct LogChunk {
    pub text: String,
    pub total_lines: usize,
    pub start_line: usize,
    pub has_more: bool,
}

pub async fn get_log_chunk(path: &str, token: &str) -> Result<LogChunk, String> {
    let mut req = Request::get(path);
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let resp = req.send().await.map_err(|e| format!("网络请求失败: {e}"))?;
    let status = resp.status();
    let headers = resp.headers();
    let total_lines = headers
        .get("x-anvil-total-lines")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let start_line = headers
        .get("x-anvil-start-line")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1);
    let has_more = headers
        .get("x-anvil-has-more")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let text = resp.text().await.map_err(|e| format!("读取响应失败: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(parse_err_text(status, &text));
    }
    Ok(LogChunk {
        text,
        total_lines,
        start_line,
        has_more,
    })
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
}

impl ApiError {
    pub fn code_or_zero(&self) -> u16 {
        self.status.unwrap_or(0)
    }
}

pub async fn send_json<B: Serialize, T: DeserializeOwned>(
    method: &str,
    path: &str,
    token: &str,
    body: &B,
) -> Result<T, String> {
    send_json_detailed(method, path, token, body)
        .await
        .map_err(|e| e.message)
}

pub async fn send_json_detailed<B: Serialize, T: DeserializeOwned>(
    method: &str,
    path: &str,
    token: &str,
    body: &B,
) -> Result<T, ApiError> {
    let builder = match method {
        "PUT" => Request::put(path),
        "DELETE" => Request::delete(path),
        _ => Request::post(path),
    };
    let mut req = builder.header("Content-Type", "application/json");
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let raw = serde_json::to_string(body).map_err(|e| ApiError {
        status: None,
        message: format!("序列化失败: {e}"),
    })?;
    let resp = req
        .body(raw)
        .map_err(|e| ApiError {
            status: None,
            message: format!("构建请求失败: {e}"),
        })?
        .send()
        .await
        .map_err(|e| ApiError {
            status: None,
            message: format!("网络请求失败: {e}"),
        })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| ApiError {
        status: Some(status),
        message: format!("读取响应失败: {e}"),
    })?;
    if !(200..300).contains(&status) {
        return Err(ApiError {
            status: Some(status),
            message: parse_err_text(status, &text),
        });
    }
    serde_json::from_str(&text).map_err(|e| ApiError {
        status: Some(status),
        message: format!("解析响应失败: {e}"),
    })
}

pub async fn send_empty(
    method: &str,
    path: &str,
    token: &str,
    body: Option<String>,
) -> Result<(), String> {
    let builder = match method {
        "PUT" => Request::put(path),
        "DELETE" => Request::delete(path),
        _ => Request::post(path),
    };
    let mut req = builder.header("Content-Type", "application/json");
    if !token.is_empty() {
        req = req.header("Authorization", &format!("Bearer {token}"));
    }
    let req = if let Some(b) = body {
        req.body(b).map_err(|e| format!("构建请求失败: {e}"))?
    } else {
        req.build().map_err(|e| format!("构建请求失败: {e}"))?
    };
    let resp = req.send().await.map_err(|e| format!("网络请求失败: {e}"))?;
    let status = resp.status();
    if !(200..300).contains(&status) {
        let text = resp.text().await.unwrap_or_default();
        return Err(parse_err_text(status, &text));
    }
    Ok(())
}

pub fn encode_uri_component(s: &str) -> String {
    js_sys::encode_uri_component(s)
        .as_string()
        .unwrap_or_else(|| s.to_string())
}
