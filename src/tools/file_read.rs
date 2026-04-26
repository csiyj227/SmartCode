use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::Path;

use crate::agent::context::ToolUseContext;
use crate::tools::r#trait::Tool;
use crate::tools::result::ToolResult;

/// Maximum bytes for hex preview of binary files
#[allow(dead_code)]
const HEX_PREVIEW_BYTES: usize = 256;

/// Maximum symlink resolution depth to prevent loops
const MAX_SYMLINK_DEPTH: u32 = 40;

/// 文件读取工具
///
/// 支持读取文本文件、PDF（通过外部工具）、Jupyter Notebook 和图片文件。
/// 包含安全限制：拦截设备文件、检测二进制文件。
pub struct FileReadTool;

/// 被拦截的设备/系统路径前缀
const BLOCKED_READ_PATHS: &[&str] = &[
    "/dev/", "/proc/", "/sys/",
    // macOS 特殊路径
    "/system/volumes/",
];

/// 图片文件最大大小（5MB raw = ~6.67MB base64）— Anthropic API limit
const MAX_IMAGE_SIZE: u64 = 5 * 1024 * 1024;

/// 图片最大像素维度
const MAX_IMAGE_DIMENSION: u32 = 12_000;

/// 默认读取行数限制
const DEFAULT_LINE_LIMIT: usize = 2000;

/// 图片 MIME 类型映射
fn image_mime_type(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "tiff" | "tif" => "image/tiff",
        _ => "application/octet-stream",
    }
}

/// 检测路径是否为被拦截的设备/系统路径
fn is_blocked_path(path: &str) -> bool {
    let normalized = path.to_lowercase();
    BLOCKED_READ_PATHS.iter().any(|prefix| normalized.starts_with(prefix))
}

/// 文件类型（通过 magic bytes 检测）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedFileType {
    /// PDF 文件
    Pdf,
    /// PNG 图片
    Png,
    /// JPEG 图片
    Jpeg,
    /// GIF 图片
    Gif,
    /// WebP 图片
    WebP,
    /// ELF 可执行文件
    Elf,
    /// Mach-O 可执行文件
    MachO,
    /// ZIP 压缩包（也包括 .jar, .docx 等）
    Zip,
    /// Gzip 压缩
    Gzip,
    /// SQLite 数据库
    Sqlite,
    /// 普通文本或未知
    Unknown,
}

impl DetectedFileType {
    /// 根据文件头部 magic bytes 检测文件类型
    pub fn from_magic_bytes(data: &[u8]) -> Self {
        if data.len() < 4 {
            return Self::Unknown;
        }
        // PDF: %PDF
        if data.starts_with(b"%PDF") {
            return Self::Pdf;
        }
        // PNG: 89 50 4E 47 0D 0A 1A 0A
        if data.len() >= 8 && data[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
            return Self::Png;
        }
        // JPEG: FF D8 FF
        if data[..3] == [0xFF, 0xD8, 0xFF] {
            return Self::Jpeg;
        }
        // GIF: GIF87a or GIF89a
        if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            return Self::Gif;
        }
        // WebP: RIFF....WEBP
        if data.len() >= 12 && data[..4] == *b"RIFF" && data[8..12] == *b"WEBP" {
            return Self::WebP;
        }
        // ELF: 7F 45 4C 46
        if data[..4] == [0x7F, 0x45, 0x4C, 0x46] {
            return Self::Elf;
        }
        // Mach-O: CF FA ED FE (64-bit) or CE FA ED FE (32-bit)
        if data[..4] == [0xCF, 0xFA, 0xED, 0xFE] || data[..4] == [0xCE, 0xFA, 0xED, 0xFE] {
            return Self::MachO;
        }
        // ZIP: PK (50 4B 03 04)
        if data[..4] == [0x50, 0x4B, 0x03, 0x04] {
            return Self::Zip;
        }
        // Gzip: 1F 8B
        if data[..2] == [0x1F, 0x8B] {
            return Self::Gzip;
        }
        // SQLite: "SQLite format 3\0"
        if data.len() >= 16 && data.starts_with(b"SQLite format 3\0") {
            return Self::Sqlite;
        }
        Self::Unknown
    }

    /// 是否为图片类型
    pub fn is_image(&self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Gif | Self::WebP)
    }

    /// 是否为已知二进制类型
    pub fn is_known_binary(&self) -> bool {
        !matches!(self, Self::Unknown)
    }

    /// 获取文件类型的描述名称
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Png => "PNG image",
            Self::Jpeg => "JPEG image",
            Self::Gif => "GIF image",
            Self::WebP => "WebP image",
            Self::Elf => "ELF executable",
            Self::MachO => "Mach-O executable",
            Self::Zip => "ZIP archive",
            Self::Gzip => "Gzip compressed",
            Self::Sqlite => "SQLite database",
            Self::Unknown => "unknown",
        }
    }
}

/// 文件编码检测结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Latin1,
    Unknown,
}

impl TextEncoding {
    /// 从文件内容检测编码
    pub fn detect(data: &[u8]) -> Self {
        if data.is_empty() {
            return Self::Utf8;
        }
        // BOM 检测
        if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
            return Self::Utf8Bom;
        }
        if data.starts_with(&[0xFF, 0xFE]) {
            return Self::Utf16Le;
        }
        if data.starts_with(&[0xFE, 0xFF]) {
            return Self::Utf16Be;
        }
        // 尝试 UTF-8
        if std::str::from_utf8(data).is_ok() {
            return Self::Utf8;
        }
        // 检测是否可能是 Latin-1（ISO-8859-1）
        // Latin-1 不会有 0x80-0x9F 范围的控制字符在实际文本中大量出现
        let suspicious_count = data.iter()
            .filter(|&&b| (0x80..=0x9F).contains(&b))
            .count();
        if suspicious_count < data.len() / 20 {
            return Self::Latin1;
        }
        Self::Unknown
    }

    /// 编码名称
    pub fn name(&self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "Latin-1",
            Self::Unknown => "unknown",
        }
    }
}

/// 检测文件扩展名是否为 Jupyter notebook
pub fn is_notebook_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ipynb"))
        .unwrap_or(false)
}

/// 检测内容是否可能是二进制文件
///
/// 检查前 8000 字节中是否有 null 字节（\x00）。
/// 文本文件几乎不可能包含 null 字节，而二进制文件通常会。
fn is_likely_binary(content: &[u8]) -> bool {
    if content.is_empty() {
        return false;
    }
    // 先检查 magic bytes 快速路径
    let detected = DetectedFileType::from_magic_bytes(content);
    if detected.is_known_binary() {
        return true;
    }
    let check_len = content.len().min(8000);
    content[..check_len].contains(&0)
}

/// 计算大文件的行偏移和限制范围
///
/// 返回 (start_byte_offset, end_byte_offset) 对应给定行范围
pub fn compute_line_byte_range(content: &[u8], line_offset: usize, line_limit: usize) -> (usize, usize) {
    let mut current_line = 0;
    let mut start_byte = 0;
    let mut found_start = false;

    for (i, &byte) in content.iter().enumerate() {
        if !found_start && current_line == line_offset {
            start_byte = i;
            found_start = true;
        }
        if byte == b'\n' {
            current_line += 1;
            if found_start && current_line >= line_offset + line_limit {
                return (start_byte, i + 1);
            }
        }
    }

    if !found_start {
        return (content.len(), content.len());
    }
    (start_byte, content.len())
}

/// 检测文件是否为符号链接指向被拦截路径
async fn resolve_and_check_blocked(path: &Path) -> Option<String> {
    if let Ok(resolved) = tokio::fs::canonicalize(path).await {
        let resolved_str = resolved.to_string_lossy();
        if is_blocked_path(&resolved_str) {
            return Some(format!(
                "拒绝读取: {} 指向系统路径 {}",
                path.display(),
                resolved_str
            ));
        }
    }
    None
}

#[async_trait]
impl Tool for FileReadTool {
    fn name(&self) -> &str { "Read" }
    fn aliases(&self) -> Vec<&str> { vec!["FileRead"] }
    fn description(&self) -> &str {
        "读取本地文件。支持文本、PDF（pages 参数）、Jupyter notebook 和图片文件。"
    }

    fn prompt(&self) -> String {
        r#"Reads a file from the local filesystem. You can access any file directly by using this tool.

Usage:
- The file_path parameter must be an absolute path, not a relative path
- By default, it reads up to 2000 lines starting from the beginning of the file
- You can optionally specify a line offset and limit (especially handy for long files), but it's recommended to read the whole file by not providing these parameters
- Results are returned using cat -n format, with line numbers starting at 1
- This tool allows reading images (eg PNG, JPG, etc). When reading an image file the contents are presented visually.
- This tool can read PDF files (.pdf). For large PDFs (more than 10 pages), you MUST provide the pages parameter to read specific page ranges (e.g., pages: "1-5"). Maximum 20 pages per request.
- This tool can read Jupyter notebooks (.ipynb files) and returns all cells with their outputs, combining code, text, and visualizations.
- This tool can only read files, not directories. To read a directory, use an ls command via the Bash tool.
- If you read a file that exists but has empty contents you will receive a system reminder warning in place of file contents.

IMPORTANT: You must use the Read tool at least once on a file before editing it with the Edit tool."#.to_string()
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "file_path": { "type": "string", "description": "文件的绝对路径" },
                "offset": { "type": "integer", "description": "起始行号（从 0 开始）" },
                "limit": { "type": "integer", "description": "读取行数（默认 2000）" },
                "pages": { "type": "string", "description": "PDF 页码范围（如 1-5、3、10-20），最多 20 页" }
            },
            "required": ["file_path"]
        })
    }

    fn is_read_only(&self, _input: &Value) -> bool { true }
    fn is_concurrency_safe(&self, _input: &Value) -> bool { true }

    async fn call(&self, input: Value, context: &ToolUseContext) -> anyhow::Result<ToolResult> {
        let path = input["file_path"].as_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 'file_path'"))?;

        // 1. 设备/系统路径拦截（在路径验证之前）
        if is_blocked_path(path) {
            return Ok(ToolResult::error(format!(
                "拒绝读取系统/设备路径: {}。这些路径可能导致挂起或安全问题。",
                path
            )));
        }

        // 2. 路径安全检查（读操作）
        let validated = match super::file_security::FilePathValidator::validate(path, &context.cwd, false) {
            Ok(p) => p,
            Err(e) => return Ok(ToolResult::error(e)),
        };

        // 3. 检查文件是否存在
        if !validated.exists() {
            return Ok(ToolResult::error(format!("文件不存在: {}", path)));
        }

        // 4. 检查符号链接是否指向被拦截路径
        if let Some(err) = resolve_and_check_blocked(&validated).await {
            return Ok(ToolResult::error(err));
        }

        // 5. 记录文件读取时间戳（用于 FileEditTool 过期检测）
        context.record_file_read(path);

        // 6. 根据扩展名分发
        let ext = validated.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        match ext.as_str() {
            "pdf" => self.read_pdf(&validated, &input).await,
            "ipynb" => self.read_notebook(&validated).await,
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tiff" | "tif" => {
                self.read_image(&validated).await
            }
            _ => self.read_text(&validated, &input).await,
        }
    }
}

impl FileReadTool {
    /// 读取普通文本文件
    async fn read_text(&self, path: &Path, input: &Value) -> anyhow::Result<ToolResult> {
        // 先读取原始字节进行二进制检测
        let raw_bytes = tokio::fs::read(path).await
            .map_err(|e| anyhow::anyhow!("读取失败 {}: {}", path.display(), e))?;

        // 二进制文件检测
        if is_likely_binary(&raw_bytes) {
            let size = raw_bytes.len();
            return Ok(ToolResult::error(format!(
                "文件 {} 似乎是二进制文件（{} bytes）。\n\
                 如果这是图片文件，请使用正确的扩展名（.png、.jpg 等）。\n\
                 如果这是文本文件，请确认文件编码。",
                path.display(), size
            )));
        }

        // 尝试 UTF-8 解码
        let content = String::from_utf8(raw_bytes)
            .map(|s| s)
            .unwrap_or_else(|e| {
                // 有损解码
                String::from_utf8_lossy(e.as_bytes()).into_owned()
            });

        // 空文件提醒
        if content.is_empty() {
            return Ok(ToolResult::success(format!(
                "<system-reminder>文件 {} 存在但内容为空</system-reminder>",
                path.display()
            )));
        }

        let offset = input["offset"].as_u64().unwrap_or(0) as usize;
        let limit = input["limit"].as_u64().unwrap_or(DEFAULT_LINE_LIMIT as u64) as usize;

        let lines: Vec<&str> = content.lines().collect();
        let total_lines = lines.len();

        // 范围检查
        if offset >= total_lines {
            return Ok(ToolResult::error(format!(
                "offset {} 超出文件总行数 {}",
                offset, total_lines
            )));
        }

        let end = (offset + limit).min(total_lines);
        let selected: String = lines[offset..end]
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{:>6}\t{}", offset + i + 1, line))
            .collect::<Vec<_>>()
            .join("\n");

        // 如果文件被截断，附加提示
        if end < total_lines {
            Ok(ToolResult::success(format!(
                "{}\n\n<system-reminder>显示了 {}-{} 行（共 {} 行）。使用 offset={} 继续读取。</system-reminder>",
                selected, offset + 1, end, total_lines, end
            )))
        } else {
            Ok(ToolResult::success(selected))
        }
    }

    /// 读取 PDF 文件（使用 pdftotext 外部命令）
    async fn read_pdf(&self, path: &Path, input: &Value) -> anyhow::Result<ToolResult> {
        let pages = input["pages"].as_str();

        // 检查文件大小：大 PDF 必须指定页码
        let metadata = tokio::fs::metadata(path).await?;
        let file_size = metadata.len();

        // 超过 10MB 的 PDF 必须指定页码范围
        if file_size > 10 * 1024 * 1024 && pages.is_none() {
            return Ok(ToolResult::error(format!(
                "PDF 文件较大（{:.1} MB）。请使用 pages 参数指定页码范围（如 pages: \"1-5\"），每次最多 20 页。",
                file_size as f64 / 1024.0 / 1024.0
            )));
        }

        let mut args = vec![path.to_string_lossy().to_string()];

        // 解析页码范围
        if let Some(page_range) = pages {
            let parts: Vec<&str> = page_range.split('-').collect();
            match parts.len() {
                1 => {
                    let page: u32 = parts[0].trim().parse()
                        .map_err(|_| anyhow::anyhow!("无效的页码: {}", parts[0]))?;
                    if page == 0 {
                        return Ok(ToolResult::error("页码从 1 开始，不能为 0"));
                    }
                    args.extend(["-f".to_string(), page.to_string(), "-l".to_string(), page.to_string()]);
                }
                2 => {
                    let first: u32 = parts[0].trim().parse()
                        .map_err(|_| anyhow::anyhow!("无效的起始页: {}", parts[0]))?;
                    let last: u32 = parts[1].trim().parse()
                        .map_err(|_| anyhow::anyhow!("无效的结束页: {}", parts[1]))?;
                    if first == 0 || last == 0 {
                        return Ok(ToolResult::error("页码从 1 开始，不能为 0"));
                    }
                    if first > last {
                        return Ok(ToolResult::error(format!(
                            "起始页 {} 不能大于结束页 {}", first, last
                        )));
                    }
                    if last - first + 1 > 20 {
                        return Ok(ToolResult::error("每次最多读取 20 页，请缩小范围"));
                    }
                    args.extend(["-f".to_string(), first.to_string(), "-l".to_string(), last.to_string()]);
                }
                _ => return Ok(ToolResult::error("页码格式错误，支持: 3 或 1-5")),
            }
        }

        args.push("-".to_string()); // 输出到 stdout

        let output = tokio::process::Command::new("pdftotext")
            .args(&args)
            .output()
            .await;

        match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout).to_string();
                if text.trim().is_empty() {
                    Ok(ToolResult::success("PDF 页面无文本内容（可能是扫描件或纯图片 PDF）"))
                } else {
                    Ok(ToolResult::success(text))
                }
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                Ok(ToolResult::error(format!("PDF 读取失败: {}", stderr)))
            }
            Err(_) => {
                Ok(ToolResult::error(
                    "pdftotext 未安装。请安装 poppler-utils：\n  macOS: brew install poppler\n  Linux: apt install poppler-utils"
                ))
            }
        }
    }

    /// 读取 Jupyter Notebook
    ///
    /// 解析 .ipynb JSON 格式，渲染所有 cell 类型和输出类型。
    async fn read_notebook(&self, path: &Path) -> anyhow::Result<ToolResult> {
        let content = tokio::fs::read_to_string(path).await?;
        let notebook: Value = serde_json::from_str(&content)
            .map_err(|e| anyhow::anyhow!("Notebook JSON 解析失败: {}", e))?;

        let cells = notebook["cells"].as_array()
            .ok_or_else(|| anyhow::anyhow!("Notebook 缺少 cells"))?;

        // 提取 kernel 信息
        let kernel_info = notebook["metadata"]["kernelspec"]["display_name"]
            .as_str()
            .unwrap_or("unknown");

        let mut output = format!("Jupyter Notebook: {} (kernel: {})\n\n", path.display(), kernel_info);

        for (i, cell) in cells.iter().enumerate() {
            let cell_type = cell["cell_type"].as_str().unwrap_or("unknown");
            let cell_id = cell["id"].as_str().unwrap_or("");

            // 提取 source（可以是字符串或字符串数组）
            let source = extract_notebook_text(&cell["source"]);

            // 执行计数（code cells）
            let exec_count = cell["execution_count"].as_u64()
                .map(|n| format!(" [{}]", n))
                .unwrap_or_default();

            let id_suffix = if cell_id.is_empty() {
                String::new()
            } else {
                format!(" id={}", cell_id)
            };

            output.push_str(&format!(
                "--- Cell {}{} ({}{}) ---\n",
                i, id_suffix, cell_type, exec_count
            ));
            output.push_str(&source);
            if !source.ends_with('\n') {
                output.push('\n');
            }

            // 渲染输出（仅 code 单元格）
            if cell_type == "code" {
                if let Some(outputs) = cell["outputs"].as_array() {
                    for cell_out in outputs {
                        self.render_notebook_output(&mut output, cell_out);
                    }
                }
            }
            output.push('\n');
        }

        Ok(ToolResult::success(output))
    }

    /// 渲染单个 notebook 输出
    fn render_notebook_output(&self, output: &mut String, cell_out: &Value) {
        let output_type = cell_out["output_type"].as_str().unwrap_or("");

        match output_type {
            "stream" => {
                let name = cell_out["name"].as_str().unwrap_or("stdout");
                let text = extract_notebook_text(&cell_out["text"]);
                if !text.is_empty() {
                    output.push_str(&format!("[{}]\n{}", name, text));
                    if !text.ends_with('\n') {
                        output.push('\n');
                    }
                }
            }
            "execute_result" | "display_data" => {
                let data = &cell_out["data"];
                // 优先显示 text/plain
                if let Some(text) = data["text/plain"].as_str() {
                    output.push_str(&format!("[Output]\n{}\n", text));
                } else if let Some(arr) = data["text/plain"].as_array() {
                    let text = extract_notebook_text_from_array(arr);
                    if !text.is_empty() {
                        output.push_str(&format!("[Output]\n{}\n", text));
                    }
                }
                // text/html 提示
                if data["text/html"].is_string() || data["text/html"].is_array() {
                    output.push_str("[HTML output omitted]\n");
                }
                // 图片提示
                if data["image/png"].is_string() {
                    output.push_str("[PNG image output]\n");
                }
                if data["image/jpeg"].is_string() {
                    output.push_str("[JPEG image output]\n");
                }
                if data["image/svg+xml"].is_string() || data["image/svg+xml"].is_array() {
                    output.push_str("[SVG image output]\n");
                }
            }
            "error" => {
                let ename = cell_out["ename"].as_str().unwrap_or("Error");
                let evalue = cell_out["evalue"].as_str().unwrap_or("");
                output.push_str(&format!("[Error: {} — {}]\n", ename, evalue));
                // 渲染 traceback（去除 ANSI 转义序列）
                if let Some(tb) = cell_out["traceback"].as_array() {
                    for line in tb {
                        if let Some(s) = line.as_str() {
                            output.push_str(&strip_ansi_escapes(s));
                            output.push('\n');
                        }
                    }
                }
            }
            _ => {
                // 兼容旧版或未知输出类型
                if let Some(text) = cell_out["text"].as_array() {
                    output.push_str("[Output]\n");
                    for line in text {
                        if let Some(s) = line.as_str() {
                            output.push_str(s);
                        }
                    }
                    if !output.ends_with('\n') {
                        output.push('\n');
                    }
                }
            }
        }
    }

    /// 读取图片文件 — 返回 base64 编码的图片数据
    async fn read_image(&self, path: &Path) -> anyhow::Result<ToolResult> {
        let metadata = tokio::fs::metadata(path).await?;
        let size = metadata.len();

        // 文件大小检查
        if size > MAX_IMAGE_SIZE {
            return Ok(ToolResult::error(format!(
                "图片文件过大: {:.1} MB（限制 {} MB）",
                size as f64 / 1024.0 / 1024.0,
                MAX_IMAGE_SIZE / 1024 / 1024
            )));
        }

        if size == 0 {
            return Ok(ToolResult::error(format!("图片文件为空: {}", path.display())));
        }

        let ext = path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("unknown")
            .to_lowercase();

        let mime = image_mime_type(&ext);

        // SVG 作为文本读取（不需要 base64）
        if ext == "svg" {
            let svg_content = tokio::fs::read_to_string(path).await
                .map_err(|e| anyhow::anyhow!("SVG 读取失败: {}", e))?;
            return Ok(ToolResult {
                output: crate::tools::result::ToolOutput::Json(json!({
                    "type": "image",
                    "format": "svg",
                    "mime_type": mime,
                    "path": path.to_string_lossy(),
                    "size_bytes": size,
                    "content": svg_content,
                    "encoding": "text",
                })),
                is_error: false,
                metadata: None,
            });
        }

        // 二进制图片：读取并 base64 编码
        let raw_bytes = tokio::fs::read(path).await
            .map_err(|e| anyhow::anyhow!("图片读取失败: {}", e))?;

        // 维度验证（提取元数据）
        let image_info = ImageInfo::detect(&raw_bytes);
        if let Some(ref info) = image_info {
            if info.width > MAX_IMAGE_DIMENSION || info.height > MAX_IMAGE_DIMENSION {
                return Ok(ToolResult::error(format!(
                    "图片尺寸过大: {}x{} (最大 {}x{})。请缩小图片后重试。",
                    info.width, info.height, MAX_IMAGE_DIMENSION, MAX_IMAGE_DIMENSION,
                )));
            }
        }

        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&raw_bytes);

        // 构建元数据（含维度信息）
        let mut meta = json!({
            "type": "image",
            "format": ext,
            "mime_type": mime,
            "path": path.to_string_lossy(),
            "size_bytes": size,
            "content": b64,
            "encoding": "base64",
        });
        if let Some(ref info) = image_info {
            meta["width"] = json!(info.width);
            meta["height"] = json!(info.height);
        }

        Ok(ToolResult {
            output: crate::tools::result::ToolOutput::Json(meta),
            is_error: false,
            metadata: None,
        })
    }
}

/// 从 notebook 的 source 字段提取文本
///
/// source 可以是字符串或字符串数组
fn extract_notebook_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(arr) => extract_notebook_text_from_array(arr),
        _ => String::new(),
    }
}

/// 从字符串数组提取文本
fn extract_notebook_text_from_array(arr: &[Value]) -> String {
    arr.iter()
        .filter_map(|v| v.as_str())
        .collect::<Vec<_>>()
        .join("")
}

/// 去除 ANSI 转义序列（用于清理 notebook traceback）
fn strip_ansi_escapes(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // 跳过 ESC[ ... m 序列
            if chars.peek() == Some(&'[') {
                chars.next(); // consume '['
                while let Some(&next) = chars.peek() {
                    chars.next();
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

// ── PDF text extraction (pure Rust, basic) ──

/// Attempt basic PDF text extraction without external tools.
///
/// This parses the PDF cross-reference table and stream objects to find
/// text content. Falls back to pdftotext external command when the
/// internal parser cannot handle the file.
pub fn extract_pdf_text_basic(data: &[u8]) -> Option<String> {
    // Look for text between BT ... ET operators in content streams
    let content = String::from_utf8_lossy(data);
    let mut result = String::new();
    let mut in_text_block = false;
    let mut current_line = String::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "BT" {
            in_text_block = true;
            continue;
        }
        if trimmed == "ET" {
            in_text_block = false;
            if !current_line.is_empty() {
                result.push_str(&current_line);
                result.push('\n');
                current_line.clear();
            }
            continue;
        }
        if in_text_block {
            // Extract text from Tj, TJ, ', " operators
            if let Some(text) = extract_pdf_text_operator(trimmed) {
                current_line.push_str(&text);
            }
        }
    }

    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

/// Extract text from a PDF text-showing operator line.
///
/// Handles Tj (show string), ' (move to next line and show string),
/// and basic TJ (show array) operators.
fn extract_pdf_text_operator(line: &str) -> Option<String> {
    // Handle (text) Tj
    if line.ends_with("Tj") || line.ends_with('\'') {
        if let Some(start) = line.find('(') {
            if let Some(end) = line.rfind(')') {
                if start < end {
                    return Some(unescape_pdf_string(&line[start + 1..end]));
                }
            }
        }
    }
    // Handle TJ arrays: [(text1) 0 (text2)] TJ
    if line.ends_with("TJ") {
        let mut result = String::new();
        let mut i = 0;
        let bytes = line.as_bytes();
        while i < bytes.len() {
            if bytes[i] == b'(' {
                let start = i + 1;
                let mut depth = 1;
                i += 1;
                while i < bytes.len() && depth > 0 {
                    if bytes[i] == b'(' && (i == 0 || bytes[i - 1] != b'\\') {
                        depth += 1;
                    } else if bytes[i] == b')' && (i == 0 || bytes[i - 1] != b'\\') {
                        depth -= 1;
                    }
                    if depth > 0 {
                        i += 1;
                    }
                }
                if i < bytes.len() {
                    let s = String::from_utf8_lossy(&bytes[start..i]);
                    result.push_str(&unescape_pdf_string(&s));
                }
            }
            i += 1;
        }
        if !result.is_empty() {
            return Some(result);
        }
    }
    None
}

/// Unescape PDF string escapes like \\n, \\r, \\t, \\(, \\)
fn unescape_pdf_string(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => result.push('\n'),
                Some('r') => result.push('\r'),
                Some('t') => result.push('\t'),
                Some('(') => result.push('('),
                Some(')') => result.push(')'),
                Some('\\') => result.push('\\'),
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                }
                None => result.push('\\'),
            }
        } else {
            result.push(c);
        }
    }
    result
}

// ── Image metadata reading ──

/// Basic image info extracted from file headers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    /// Image width in pixels
    pub width: u32,
    /// Image height in pixels
    pub height: u32,
    /// Image format name
    pub format: String,
    /// Bits per pixel (if detectable)
    pub bits_per_pixel: Option<u32>,
    /// Color type description
    pub color_type: Option<String>,
}

impl ImageInfo {
    /// Read image dimensions from PNG header
    pub fn from_png(data: &[u8]) -> Option<Self> {
        // PNG IHDR chunk starts at offset 8 (after signature)
        // chunk length (4) + "IHDR" (4) + width (4) + height (4)
        if data.len() < 24 {
            return None;
        }
        // Verify IHDR chunk type at offset 12
        if &data[12..16] != b"IHDR" {
            return None;
        }
        let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        let bit_depth = if data.len() > 24 { Some(data[24] as u32) } else { None };
        let color_type = if data.len() > 25 {
            Some(match data[25] {
                0 => "Grayscale".to_string(),
                2 => "RGB".to_string(),
                3 => "Indexed".to_string(),
                4 => "Grayscale+Alpha".to_string(),
                6 => "RGBA".to_string(),
                n => format!("Unknown({})", n),
            })
        } else {
            None
        };
        Some(ImageInfo {
            width,
            height,
            format: "PNG".to_string(),
            bits_per_pixel: bit_depth,
            color_type,
        })
    }

    /// Read image dimensions from JPEG header
    pub fn from_jpeg(input: &[u8]) -> Option<Self> {
        // Scan for SOF0 (0xFFC0) or SOF2 (0xFFC2) marker
        let data = input;
        let mut i = 2; // Skip SOI marker (FF D8)
        while i + 1 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            if marker == 0xC0 || marker == 0xC2 {
                // SOF marker found
                if i + 9 < data.len() {
                    let height = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                    let width = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
                    let components = if i + 9 < data.len() { data[i + 9] } else { 0 };
                    return Some(ImageInfo {
                        width,
                        height,
                        format: "JPEG".to_string(),
                        bits_per_pixel: Some(components as u32 * 8),
                        color_type: Some(match components {
                            1 => "Grayscale".to_string(),
                            3 => "YCbCr".to_string(),
                            4 => "CMYK".to_string(),
                            n => format!("{}ch", n),
                        }),
                    });
                }
                return None;
            }
            // Skip marker segment
            if i + 3 < data.len() {
                let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
                i += 2 + len;
            } else {
                break;
            }
        }
        None
    }

    /// Read image dimensions from GIF header
    pub fn from_gif(data: &[u8]) -> Option<Self> {
        // GIF header: signature (6) + width (2 LE) + height (2 LE)
        if data.len() < 10 {
            return None;
        }
        let width = u16::from_le_bytes([data[6], data[7]]) as u32;
        let height = u16::from_le_bytes([data[8], data[9]]) as u32;
        Some(ImageInfo {
            width,
            height,
            format: "GIF".to_string(),
            bits_per_pixel: None,
            color_type: Some("Indexed".to_string()),
        })
    }

    /// Detect and read image metadata from raw bytes
    pub fn detect(data: &[u8]) -> Option<Self> {
        let file_type = DetectedFileType::from_magic_bytes(data);
        match file_type {
            DetectedFileType::Png => Self::from_png(data),
            DetectedFileType::Jpeg => Self::from_jpeg(data),
            DetectedFileType::Gif => Self::from_gif(data),
            _ => None,
        }
    }

    /// Format as human-readable summary
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{} {}x{}", self.format, self.width, self.height)];
        if let Some(bpp) = self.bits_per_pixel {
            parts.push(format!("{}bpp", bpp));
        }
        if let Some(ref ct) = self.color_type {
            parts.push(ct.clone());
        }
        parts.join(", ")
    }
}

// ── Binary hex preview ──

/// Generate a hex dump preview of binary data.
///
/// Shows offset, hex bytes, and ASCII representation similar to `xxd`.
pub fn hex_preview(data: &[u8], max_bytes: usize) -> String {
    let show_len = data.len().min(max_bytes);
    let mut result = String::new();
    for offset in (0..show_len).step_by(16) {
        // Offset
        result.push_str(&format!("{:08x}: ", offset));
        // Hex bytes
        let line_end = (offset + 16).min(show_len);
        for i in offset..offset + 16 {
            if i < line_end {
                result.push_str(&format!("{:02x} ", data[i]));
            } else {
                result.push_str("   ");
            }
            if i == offset + 7 {
                result.push(' ');
            }
        }
        result.push(' ');
        // ASCII
        for i in offset..line_end {
            let b = data[i];
            if b >= 0x20 && b < 0x7f {
                result.push(b as char);
            } else {
                result.push('.');
            }
        }
        result.push('\n');
    }
    if data.len() > max_bytes {
        result.push_str(&format!("... ({} bytes total, showing first {})\n", data.len(), max_bytes));
    }
    result
}

// ── Encoding decode helpers ──

/// Decode UTF-16 LE bytes to a String
pub fn decode_utf16_le(input: &[u8]) -> String {
    let u16s: Vec<u16> = input
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&u16s)
}

/// Decode UTF-16 BE bytes to a String
pub fn decode_utf16_be(input: &[u8]) -> String {
    let u16s: Vec<u16> = input
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&u16s)
}

/// Decode bytes with auto-detected encoding, returning (text, encoding_name)
pub fn decode_with_detection(data: &[u8]) -> (String, &'static str) {
    let encoding = TextEncoding::detect(data);
    match encoding {
        TextEncoding::Utf8Bom => {
            (String::from_utf8_lossy(&data[3..]).into_owned(), "UTF-8 with BOM")
        }
        TextEncoding::Utf16Le => {
            (decode_utf16_le(&data[2..]), "UTF-16 LE")
        }
        TextEncoding::Utf16Be => {
            (decode_utf16_be(&data[2..]), "UTF-16 BE")
        }
        TextEncoding::Latin1 => {
            // Latin-1 is a direct byte-to-char mapping for 0x00-0xFF
            let text: String = data.iter().map(|&b| b as char).collect();
            (text, "Latin-1")
        }
        TextEncoding::Utf8 => {
            (String::from_utf8_lossy(data).into_owned(), "UTF-8")
        }
        TextEncoding::Unknown => {
            (String::from_utf8_lossy(data).into_owned(), "unknown (lossy UTF-8)")
        }
    }
}

// ── Symlink safety ──

/// Resolve a symlink chain with depth limit, returning the final real path
/// or an error if a loop or blocked path is detected.
pub fn resolve_symlink_safe(path: &Path) -> Result<std::path::PathBuf, String> {
    let mut current = path.to_path_buf();
    let mut depth = 0u32;

    loop {
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                depth += 1;
                if depth > MAX_SYMLINK_DEPTH {
                    return Err(format!(
                        "Symlink resolution exceeded maximum depth ({}): {}",
                        MAX_SYMLINK_DEPTH,
                        path.display()
                    ));
                }
                match std::fs::read_link(&current) {
                    Ok(target) => {
                        if target.is_absolute() {
                            current = target;
                        } else {
                            current = current
                                .parent()
                                .unwrap_or_else(|| Path::new("/"))
                                .join(&target);
                        }
                    }
                    Err(e) => {
                        return Err(format!(
                            "Failed to read symlink {}: {}",
                            current.display(),
                            e
                        ));
                    }
                }
            }
            Ok(_) => {
                // Not a symlink, check if final target is blocked
                let resolved_str = current.to_string_lossy();
                if is_blocked_path(&resolved_str) {
                    return Err(format!(
                        "Symlink {} resolves to blocked path: {}",
                        path.display(),
                        resolved_str
                    ));
                }
                return Ok(current);
            }
            Err(e) => {
                return Err(format!(
                    "Cannot stat {}: {}",
                    current.display(),
                    e
                ));
            }
        }
    }
}

// ── Jupyter notebook enhanced parsing ──

/// Parse notebook metadata for richer display
pub fn parse_notebook_metadata(notebook: &Value) -> String {
    let mut info = Vec::new();

    if let Some(kernel) = notebook["metadata"]["kernelspec"]["display_name"].as_str() {
        info.push(format!("Kernel: {}", kernel));
    }
    if let Some(lang) = notebook["metadata"]["kernelspec"]["language"].as_str() {
        info.push(format!("Language: {}", lang));
    }
    if let Some(nbformat) = notebook["nbformat"].as_u64() {
        let minor = notebook["nbformat_minor"].as_u64().unwrap_or(0);
        info.push(format!("Format: {}.{}", nbformat, minor));
    }
    if let Some(cells) = notebook["cells"].as_array() {
        let code_count = cells.iter().filter(|c| c["cell_type"].as_str() == Some("code")).count();
        let md_count = cells.iter().filter(|c| c["cell_type"].as_str() == Some("markdown")).count();
        let raw_count = cells.iter().filter(|c| c["cell_type"].as_str() == Some("raw")).count();
        info.push(format!("Cells: {} total ({} code, {} markdown, {} raw)",
            cells.len(), code_count, md_count, raw_count));
    }

    info.join(" | ")
}

// ── File type detection from extension with fallback ──

/// Map a file extension to a human-readable type name.
/// Falls back to magic bytes detection if extension is unrecognized.
pub fn describe_file_type(path: &Path, data: &[u8]) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let from_ext = match ext.as_str() {
        "rs" => "Rust source",
        "py" => "Python source",
        "js" => "JavaScript source",
        "ts" => "TypeScript source",
        "tsx" => "TypeScript JSX source",
        "jsx" => "JavaScript JSX source",
        "json" => "JSON",
        "toml" => "TOML",
        "yaml" | "yml" => "YAML",
        "xml" => "XML",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "md" => "Markdown",
        "txt" => "Plain text",
        "sh" | "bash" => "Shell script",
        "go" => "Go source",
        "java" => "Java source",
        "c" => "C source",
        "cpp" | "cc" | "cxx" => "C++ source",
        "h" | "hpp" => "C/C++ header",
        "rb" => "Ruby source",
        "php" => "PHP source",
        "swift" => "Swift source",
        "kt" | "kts" => "Kotlin source",
        "sql" => "SQL",
        "csv" => "CSV",
        "log" => "Log file",
        "pdf" => "PDF document",
        "ipynb" => "Jupyter Notebook",
        _ => "",
    };

    if !from_ext.is_empty() {
        return from_ext.to_string();
    }

    // Fall back to magic bytes
    let detected = DetectedFileType::from_magic_bytes(data);
    if detected != DetectedFileType::Unknown {
        detected.type_name().to_string()
    } else {
        "Unknown".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_properties() {
        let tool = FileReadTool;
        assert_eq!(tool.name(), "Read");
        assert_eq!(tool.aliases(), vec!["FileRead"]);
        assert!(tool.is_read_only(&json!({})));
        assert!(tool.is_concurrency_safe(&json!({})));
    }

    #[test]
    fn test_input_schema() {
        let tool = FileReadTool;
        let schema = tool.input_schema();
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 1);
        assert_eq!(required[0], "file_path");

        let props = schema["properties"].as_object().unwrap();
        assert!(props.contains_key("file_path"));
        assert!(props.contains_key("offset"));
        assert!(props.contains_key("limit"));
        assert!(props.contains_key("pages"));
    }

    #[test]
    fn test_extension_dispatch_logic() {
        let pdf = Path::new("/test/file.pdf");
        assert_eq!(pdf.extension().and_then(|e| e.to_str()).unwrap(), "pdf");

        let notebook = Path::new("/test/analysis.ipynb");
        assert_eq!(notebook.extension().and_then(|e| e.to_str()).unwrap(), "ipynb");

        let image_exts = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "tiff", "tif"];
        for ext in image_exts {
            let path_str = format!("/test/image.{}", ext);
            let p = Path::new(&path_str);
            assert_eq!(p.extension().and_then(|e| e.to_str()).unwrap(), ext);
        }
    }

    // ── 二进制检测 ──

    #[test]
    fn test_binary_detection_with_null_bytes() {
        let binary_content = b"some text\x00more binary data";
        assert!(is_likely_binary(binary_content));
    }

    #[test]
    fn test_binary_detection_plain_text() {
        let text = b"Hello, world!\nThis is plain text.\n";
        assert!(!is_likely_binary(text));
    }

    #[test]
    fn test_binary_detection_empty() {
        assert!(!is_likely_binary(b""));
    }

    #[test]
    fn test_binary_detection_utf8_chinese() {
        let text = "你好世界，这是中文文本。".as_bytes();
        assert!(!is_likely_binary(text));
    }

    #[test]
    fn test_binary_detection_elf_header() {
        let elf = b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00";
        assert!(is_likely_binary(elf));
    }

    // ── 路径拦截 ──

    #[test]
    fn test_blocked_paths() {
        assert!(is_blocked_path("/dev/null"));
        assert!(is_blocked_path("/dev/random"));
        assert!(is_blocked_path("/proc/1/status"));
        assert!(is_blocked_path("/sys/class/net/eth0/address"));
        assert!(is_blocked_path("/System/Volumes/Data/Users"));
    }

    #[test]
    fn test_allowed_paths() {
        assert!(!is_blocked_path("/home/user/file.txt"));
        assert!(!is_blocked_path("/usr/local/bin/tool"));
        assert!(!is_blocked_path("/tmp/test.txt"));
        assert!(!is_blocked_path("/Users/user/project/src/main.rs"));
    }

    #[test]
    fn test_blocked_paths_case_insensitive() {
        assert!(is_blocked_path("/Dev/null"));
        assert!(is_blocked_path("/PROC/1/status"));
        assert!(is_blocked_path("/SYS/class"));
    }

    // ── MIME 类型 ──

    #[test]
    fn test_image_mime_types() {
        assert_eq!(image_mime_type("png"), "image/png");
        assert_eq!(image_mime_type("jpg"), "image/jpeg");
        assert_eq!(image_mime_type("jpeg"), "image/jpeg");
        assert_eq!(image_mime_type("gif"), "image/gif");
        assert_eq!(image_mime_type("webp"), "image/webp");
        assert_eq!(image_mime_type("svg"), "image/svg+xml");
        assert_eq!(image_mime_type("bmp"), "image/bmp");
        assert_eq!(image_mime_type("unknown"), "application/octet-stream");
    }

    // ── Notebook 文本提取 ──

    #[test]
    fn test_extract_notebook_text_string() {
        let val = json!("hello world");
        assert_eq!(extract_notebook_text(&val), "hello world");
    }

    #[test]
    fn test_extract_notebook_text_array() {
        let val = json!(["line 1\n", "line 2\n", "line 3"]);
        assert_eq!(extract_notebook_text(&val), "line 1\nline 2\nline 3");
    }

    #[test]
    fn test_extract_notebook_text_null() {
        let val = json!(null);
        assert_eq!(extract_notebook_text(&val), "");
    }

    // ── ANSI 转义去除 ──

    #[test]
    fn test_strip_ansi_escapes_basic() {
        let input = "\x1b[31mred text\x1b[0m";
        assert_eq!(strip_ansi_escapes(input), "red text");
    }

    #[test]
    fn test_strip_ansi_escapes_no_escapes() {
        let input = "plain text";
        assert_eq!(strip_ansi_escapes(input), "plain text");
    }

    #[test]
    fn test_strip_ansi_escapes_multiple() {
        let input = "\x1b[1;31mError\x1b[0m: \x1b[33msomething\x1b[0m";
        assert_eq!(strip_ansi_escapes(input), "Error: something");
    }

    #[test]
    fn test_strip_ansi_escapes_bold_underline() {
        let input = "\x1b[1m\x1b[4mBold Underline\x1b[0m";
        assert_eq!(strip_ansi_escapes(input), "Bold Underline");
    }

    // ── Notebook 输出渲染 ──

    #[test]
    fn test_render_notebook_stream_output() {
        let tool = FileReadTool;
        let cell_out = json!({
            "output_type": "stream",
            "name": "stdout",
            "text": ["Hello\n", "World\n"]
        });
        let mut output = String::new();
        tool.render_notebook_output(&mut output, &cell_out);
        assert!(output.contains("[stdout]"));
        assert!(output.contains("Hello"));
        assert!(output.contains("World"));
    }

    #[test]
    fn test_render_notebook_execute_result() {
        let tool = FileReadTool;
        let cell_out = json!({
            "output_type": "execute_result",
            "data": {
                "text/plain": "42"
            },
            "execution_count": 1
        });
        let mut output = String::new();
        tool.render_notebook_output(&mut output, &cell_out);
        assert!(output.contains("[Output]"));
        assert!(output.contains("42"));
    }

    #[test]
    fn test_render_notebook_error_output() {
        let tool = FileReadTool;
        let cell_out = json!({
            "output_type": "error",
            "ename": "ValueError",
            "evalue": "invalid literal",
            "traceback": [
                "\x1b[0;31mValueError\x1b[0m: invalid literal"
            ]
        });
        let mut output = String::new();
        tool.render_notebook_output(&mut output, &cell_out);
        assert!(output.contains("[Error: ValueError — invalid literal]"));
        assert!(output.contains("ValueError: invalid literal"));
        // ANSI should be stripped
        assert!(!output.contains("\x1b"));
    }

    #[test]
    fn test_render_notebook_display_data_with_image() {
        let tool = FileReadTool;
        let cell_out = json!({
            "output_type": "display_data",
            "data": {
                "text/plain": "<Figure>",
                "image/png": "iVBORw0KGg..."
            }
        });
        let mut output = String::new();
        tool.render_notebook_output(&mut output, &cell_out);
        assert!(output.contains("[Output]"));
        assert!(output.contains("<Figure>"));
        assert!(output.contains("[PNG image output]"));
    }

    // ── Magic bytes detection ──

    #[test]
    fn test_detect_pdf_magic() {
        let data = b"%PDF-1.5 some content";
        assert_eq!(DetectedFileType::from_magic_bytes(data), DetectedFileType::Pdf);
    }

    #[test]
    fn test_detect_png_magic() {
        let data = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00];
        assert_eq!(DetectedFileType::from_magic_bytes(&data), DetectedFileType::Png);
    }

    #[test]
    fn test_detect_jpeg_magic() {
        let data = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        assert_eq!(DetectedFileType::from_magic_bytes(&data), DetectedFileType::Jpeg);
    }

    #[test]
    fn test_detect_gif_magic() {
        let data = b"GIF89a\x00\x00";
        assert_eq!(DetectedFileType::from_magic_bytes(data), DetectedFileType::Gif);
    }

    #[test]
    fn test_detect_webp_magic() {
        let data = b"RIFF\x00\x00\x00\x00WEBP";
        assert_eq!(DetectedFileType::from_magic_bytes(data), DetectedFileType::WebP);
    }

    #[test]
    fn test_detect_elf_magic() {
        let data = [0x7F, 0x45, 0x4C, 0x46, 0x02];
        assert_eq!(DetectedFileType::from_magic_bytes(&data), DetectedFileType::Elf);
    }

    #[test]
    fn test_detect_zip_magic() {
        let data = [0x50, 0x4B, 0x03, 0x04, 0x00];
        assert_eq!(DetectedFileType::from_magic_bytes(&data), DetectedFileType::Zip);
    }

    #[test]
    fn test_detect_gzip_magic() {
        let data = [0x1F, 0x8B, 0x08, 0x00];
        assert_eq!(DetectedFileType::from_magic_bytes(&data), DetectedFileType::Gzip);
    }

    #[test]
    fn test_detect_unknown_magic() {
        let data = b"hello world";
        assert_eq!(DetectedFileType::from_magic_bytes(data), DetectedFileType::Unknown);
    }

    #[test]
    fn test_detect_short_data() {
        assert_eq!(DetectedFileType::from_magic_bytes(b"ab"), DetectedFileType::Unknown);
    }

    #[test]
    fn test_is_image_type() {
        assert!(DetectedFileType::Png.is_image());
        assert!(DetectedFileType::Jpeg.is_image());
        assert!(DetectedFileType::Gif.is_image());
        assert!(DetectedFileType::WebP.is_image());
        assert!(!DetectedFileType::Pdf.is_image());
        assert!(!DetectedFileType::Elf.is_image());
    }

    #[test]
    fn test_is_known_binary() {
        assert!(DetectedFileType::Pdf.is_known_binary());
        assert!(DetectedFileType::Png.is_known_binary());
        assert!(!DetectedFileType::Unknown.is_known_binary());
    }

    #[test]
    fn test_type_name() {
        assert_eq!(DetectedFileType::Pdf.type_name(), "PDF");
        assert_eq!(DetectedFileType::Png.type_name(), "PNG image");
        assert_eq!(DetectedFileType::Unknown.type_name(), "unknown");
    }

    // ── Text encoding detection ──

    #[test]
    fn test_encoding_detect_utf8() {
        assert_eq!(TextEncoding::detect(b"hello world"), TextEncoding::Utf8);
    }

    #[test]
    fn test_encoding_detect_utf8_bom() {
        let data = [0xEF, 0xBB, 0xBF, b'h', b'i'];
        assert_eq!(TextEncoding::detect(&data), TextEncoding::Utf8Bom);
    }

    #[test]
    fn test_encoding_detect_utf16_le() {
        let data = [0xFF, 0xFE, 0x48, 0x00];
        assert_eq!(TextEncoding::detect(&data), TextEncoding::Utf16Le);
    }

    #[test]
    fn test_encoding_detect_utf16_be() {
        let data = [0xFE, 0xFF, 0x00, 0x48];
        assert_eq!(TextEncoding::detect(&data), TextEncoding::Utf16Be);
    }

    #[test]
    fn test_encoding_detect_empty() {
        assert_eq!(TextEncoding::detect(b""), TextEncoding::Utf8);
    }

    #[test]
    fn test_encoding_name() {
        assert_eq!(TextEncoding::Utf8.name(), "UTF-8");
        assert_eq!(TextEncoding::Utf8Bom.name(), "UTF-8 with BOM");
        assert_eq!(TextEncoding::Latin1.name(), "Latin-1");
    }

    // ── Notebook extension detection ──

    #[test]
    fn test_is_notebook_extension_true() {
        assert!(is_notebook_extension(Path::new("/test/file.ipynb")));
        assert!(is_notebook_extension(Path::new("analysis.IPYNB")));
    }

    #[test]
    fn test_is_notebook_extension_false() {
        assert!(!is_notebook_extension(Path::new("/test/file.py")));
        assert!(!is_notebook_extension(Path::new("/test/file.json")));
    }

    // ── compute_line_byte_range ──

    #[test]
    fn test_compute_line_byte_range_start() {
        let content = b"line0\nline1\nline2\nline3\n";
        let (start, end) = compute_line_byte_range(content, 0, 2);
        assert_eq!(start, 0);
        let slice = std::str::from_utf8(&content[start..end]).unwrap();
        assert!(slice.starts_with("line0\n"));
        assert!(slice.contains("line1\n"));
    }

    #[test]
    fn test_compute_line_byte_range_offset() {
        let content = b"aaa\nbbb\nccc\nddd\n";
        let (start, end) = compute_line_byte_range(content, 1, 2);
        let slice = std::str::from_utf8(&content[start..end]).unwrap();
        assert!(slice.starts_with("bbb\n"));
        assert!(slice.contains("ccc\n"));
    }

    #[test]
    fn test_compute_line_byte_range_past_end() {
        let content = b"a\nb\n";
        let (start, end) = compute_line_byte_range(content, 0, 100);
        assert_eq!(start, 0);
        assert_eq!(end, content.len());
    }

    #[test]
    fn test_compute_line_byte_range_offset_past_end() {
        let content = b"a\nb\n";
        let (start, end) = compute_line_byte_range(content, 100, 10);
        assert_eq!(start, content.len());
        assert_eq!(end, content.len());
    }

    // ── Enhanced binary detection ──

    #[test]
    fn test_binary_detection_with_magic_bytes_pdf() {
        let data = b"%PDF-1.5 content without null bytes";
        assert!(is_likely_binary(data));
    }

    #[test]
    fn test_binary_detection_with_magic_bytes_png() {
        let mut data = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        data.extend_from_slice(b"rest of png data");
        assert!(is_likely_binary(&data));
    }

    // ── PDF text extraction ──

    #[test]
    fn test_extract_pdf_text_basic_simple() {
        let pdf_content = b"%PDF-1.4\nBT\n(Hello World) Tj\nET\n";
        let result = extract_pdf_text_basic(pdf_content);
        assert!(result.is_some());
        assert!(result.unwrap().contains("Hello World"));
    }

    #[test]
    fn test_extract_pdf_text_basic_empty() {
        let pdf_content = b"%PDF-1.4\nsome random content\n";
        let result = extract_pdf_text_basic(pdf_content);
        assert!(result.is_none());
    }

    #[test]
    fn test_extract_pdf_text_basic_multiple_blocks() {
        let pdf_content = b"%PDF-1.4\nBT\n(Line 1) Tj\nET\nBT\n(Line 2) Tj\nET\n";
        let result = extract_pdf_text_basic(pdf_content).unwrap();
        assert!(result.contains("Line 1"));
        assert!(result.contains("Line 2"));
    }

    #[test]
    fn test_extract_pdf_text_operator_tj() {
        let result = extract_pdf_text_operator("(Hello) Tj");
        assert_eq!(result, Some("Hello".to_string()));
    }

    #[test]
    fn test_extract_pdf_text_operator_tj_array() {
        let result = extract_pdf_text_operator("[(AB) 100 (CD)] TJ");
        assert_eq!(result, Some("ABCD".to_string()));
    }

    #[test]
    fn test_unescape_pdf_string() {
        assert_eq!(unescape_pdf_string("hello\\nworld"), "hello\nworld");
        assert_eq!(unescape_pdf_string("a\\(b\\)c"), "a(b)c");
        assert_eq!(unescape_pdf_string("tab\\there"), "tab\there");
        assert_eq!(unescape_pdf_string("no escape"), "no escape");
    }

    // ── Image metadata ──

    #[test]
    fn test_image_metadata_from_png() {
        // Minimal PNG header: signature + IHDR
        let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]; // PNG signature
        png.extend_from_slice(&[0x00, 0x00, 0x00, 0x0D]); // IHDR chunk length
        png.extend_from_slice(b"IHDR"); // chunk type
        png.extend_from_slice(&800u32.to_be_bytes()); // width
        png.extend_from_slice(&600u32.to_be_bytes()); // height
        png.push(8); // bit depth
        png.push(6); // color type (RGBA)
        let meta = ImageInfo::from_png(&png).unwrap();
        assert_eq!(meta.width, 800);
        assert_eq!(meta.height, 600);
        assert_eq!(meta.format, "PNG");
        assert_eq!(meta.bits_per_pixel, Some(8));
        assert_eq!(meta.color_type, Some("RGBA".to_string()));
    }

    #[test]
    fn test_image_metadata_from_png_too_short() {
        let short = vec![0x89, 0x50, 0x4E, 0x47];
        let im = ImageInfo::from_png(&short);
        assert!(im.is_none());
    }

    #[test]
    fn test_image_metadata_from_gif() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&320u16.to_le_bytes()); // width
        gif.extend_from_slice(&240u16.to_le_bytes()); // height
        let meta = ImageInfo::from_gif(&gif).unwrap();
        assert_eq!(meta.width, 320);
        assert_eq!(meta.height, 240);
        assert_eq!(meta.format, "GIF");
        assert_eq!(meta.color_type, Some("Indexed".to_string()));
    }

    #[test]
    fn test_image_metadata_detect_png() {
        let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&[0x00, 0x00, 0x00, 0x0D]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&100u32.to_be_bytes());
        png.extend_from_slice(&200u32.to_be_bytes());
        png.push(8);
        png.push(2); // RGB
        let meta = ImageInfo::detect(&png).unwrap();
        assert_eq!(meta.width, 100);
        assert_eq!(meta.height, 200);
        assert_eq!(meta.color_type, Some("RGB".to_string()));
    }

    #[test]
    fn test_image_metadata_detect_unknown() {
        assert!(ImageInfo::detect(b"not an image at all").is_none());
    }

    #[test]
    fn test_image_metadata_summary() {
        let meta = ImageInfo {
            width: 1920,
            height: 1080,
            format: "PNG".to_string(),
            bits_per_pixel: Some(8),
            color_type: Some("RGBA".to_string()),
        };
        let summary = meta.summary();
        assert!(summary.contains("1920x1080"));
        assert!(summary.contains("PNG"));
        assert!(summary.contains("8bpp"));
        assert!(summary.contains("RGBA"));
    }

    // ── Hex preview ──

    #[test]
    fn test_hex_preview_basic() {
        let input = b"Hello, World!";
        let result = hex_preview(input, 256);
        assert!(result.contains("48 65 6c 6c"));
        assert!(result.contains("Hello, World!"));
    }

    #[test]
    fn test_hex_preview_truncated() {
        let input = vec![0u8; 512];
        let result = hex_preview(&input, 32);
        assert!(result.contains("... (512 bytes total, showing first 32)"));
    }

    #[test]
    fn test_hex_preview_non_printable() {
        let input = vec![0x00, 0x01, 0x02, 0x41, 0x42, 0x7F, 0x80];
        let result = hex_preview(&input, 256);
        assert!(result.contains("...AB.."));
    }

    #[test]
    fn test_hex_preview_empty() {
        let result = hex_preview(b"", 256);
        assert!(result.is_empty());
    }

    // ── Encoding detection & decode ──

    #[test]
    fn test_decode_with_detection_utf8() {
        let (text, enc) = decode_with_detection(b"hello world");
        assert_eq!(text, "hello world");
        assert_eq!(enc, "UTF-8");
    }

    #[test]
    fn test_decode_with_detection_utf8_bom() {
        let input = [0xEF, 0xBB, 0xBF, b'H', b'i'];
        let (text, enc) = decode_with_detection(&input);
        assert_eq!(text, "Hi");
        assert_eq!(enc, "UTF-8 with BOM");
    }

    #[test]
    fn test_decode_utf16_le_function() {
        let mut bytes = Vec::new();
        for c in "AB".encode_utf16() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        assert_eq!(decode_utf16_le(&bytes), "AB");
    }

    #[test]
    fn test_decode_utf16_be_function() {
        let mut bytes = Vec::new();
        for c in "AB".encode_utf16() {
            bytes.extend_from_slice(&c.to_be_bytes());
        }
        assert_eq!(decode_utf16_be(&bytes), "AB");
    }

    // ── Symlink resolution ──

    #[test]
    fn test_resolve_symlink_safe_regular_file() {
        let tmp = tempfile::TempDir::new().unwrap();
        let file_path = tmp.path().join("regular.txt");
        std::fs::write(&file_path, "content").unwrap();
        let result = resolve_symlink_safe(&file_path);
        assert!(result.is_ok());
    }

    #[test]
    fn test_resolve_symlink_safe_nonexistent() {
        let result = resolve_symlink_safe(Path::new("/nonexistent/path/file.txt"));
        assert!(result.is_err());
    }

    // ── Notebook metadata parsing ──

    #[test]
    fn test_parse_notebook_metadata_full() {
        let nb = json!({
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": {
                "kernelspec": {
                    "display_name": "Python 3",
                    "language": "python"
                }
            },
            "cells": [
                {"cell_type": "code"},
                {"cell_type": "code"},
                {"cell_type": "markdown"},
            ]
        });
        let info = parse_notebook_metadata(&nb);
        assert!(info.contains("Kernel: Python 3"));
        assert!(info.contains("Language: python"));
        assert!(info.contains("Format: 4.5"));
        assert!(info.contains("2 code"));
        assert!(info.contains("1 markdown"));
    }

    #[test]
    fn test_parse_notebook_metadata_empty() {
        let nb = json!({});
        let info = parse_notebook_metadata(&nb);
        assert!(info.is_empty());
    }

    // ── File type description ──

    #[test]
    fn test_describe_file_type_by_extension() {
        assert_eq!(describe_file_type(Path::new("main.rs"), b""), "Rust source");
        assert_eq!(describe_file_type(Path::new("app.py"), b""), "Python source");
        assert_eq!(describe_file_type(Path::new("readme.md"), b""), "Markdown");
        assert_eq!(describe_file_type(Path::new("data.json"), b""), "JSON");
    }

    #[test]
    fn test_describe_file_type_by_magic() {
        assert_eq!(describe_file_type(Path::new("file.bin"), b"%PDF-1.4"), "PDF");
    }

    #[test]
    fn test_describe_file_type_unknown() {
        assert_eq!(describe_file_type(Path::new("file.xyz"), b"random bytes"), "Unknown");
    }

    // ── MachO detection ──

    #[test]
    fn test_detect_macho_magic() {
        let data_64 = [0xCF, 0xFA, 0xED, 0xFE, 0x07];
        assert_eq!(DetectedFileType::from_magic_bytes(&data_64), DetectedFileType::MachO);
        let data_32 = [0xCE, 0xFA, 0xED, 0xFE, 0x07];
        assert_eq!(DetectedFileType::from_magic_bytes(&data_32), DetectedFileType::MachO);
    }

    #[test]
    fn test_detect_sqlite_magic() {
        let data = b"SQLite format 3\0extra stuff here";
        assert_eq!(DetectedFileType::from_magic_bytes(data), DetectedFileType::Sqlite);
    }
}
