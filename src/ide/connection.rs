//! IDE 连接管理
//!
//! 支持 TCP 和 Unix domain socket 双向通信。
//!
//! 对标 CC: `hooks/useIdeConnectionStatus.ts`

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use super::protocol::*;

/// 连接类型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ConnectionType {
    /// TCP 连接
    Tcp { host: String, port: u16 },
    /// Unix domain socket
    #[cfg(unix)]
    Unix { path: PathBuf },
}

/// 连接状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    /// 未连接
    Disconnected,
    /// 连接中
    Connecting,
    /// 已连接
    Connected,
    /// 已认证（握手完成）
    Authenticated,
    /// 重连中
    Reconnecting,
}

/// 连接信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionInfo {
    pub state: ConnectionState,
    pub ide_name: Option<String>,
    pub ide_version: Option<String>,
    pub connected_at: Option<u64>,
    pub last_message_at: Option<u64>,
    pub connection_type: Option<ConnectionType>,
}

impl Default for ConnectionInfo {
    fn default() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            ide_name: None,
            ide_version: None,
            connected_at: None,
            last_message_at: None,
            connection_type: None,
        }
    }
}

/// IDE 连接配置
#[derive(Debug, Clone)]
pub struct ConnectionConfig {
    /// 默认监听端口
    pub tcp_port: u16,
    /// Unix socket 路径
    pub socket_path: Option<PathBuf>,
    /// 心跳间隔
    pub heartbeat_interval: Duration,
    /// 连接超时
    pub connect_timeout: Duration,
    /// 最大重连次数
    pub max_reconnect_attempts: u32,
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            tcp_port: 7860,
            socket_path: None,
            heartbeat_interval: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            max_reconnect_attempts: 5,
        }
    }
}

/// IDE 连接管理器
pub struct IdeConnection {
    config: ConnectionConfig,
    info: Arc<Mutex<ConnectionInfo>>,
    /// 接收从 IDE 来的消息
    incoming_tx: mpsc::UnboundedSender<IdeToSmartCodeMessage>,
    /// 发送到 IDE 的消息
    outgoing_rx: Arc<Mutex<mpsc::UnboundedReceiver<SmartCodeToIdeMessage>>>,
    outgoing_tx: mpsc::UnboundedSender<SmartCodeToIdeMessage>,
    /// 消息序列号
    seq: Arc<std::sync::atomic::AtomicU64>,
}

impl IdeConnection {
    pub fn new(config: ConnectionConfig) -> (Self, mpsc::UnboundedReceiver<IdeToSmartCodeMessage>) {
        let (incoming_tx, incoming_rx) = mpsc::unbounded_channel();
        let (outgoing_tx, outgoing_rx) = mpsc::unbounded_channel();

        let conn = Self {
            config,
            info: Arc::new(Mutex::new(ConnectionInfo::default())),
            incoming_tx,
            outgoing_rx: Arc::new(Mutex::new(outgoing_rx)),
            outgoing_tx,
            seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        };

        (conn, incoming_rx)
    }

    /// 发送消息到 IDE
    pub fn send(&self, msg: SmartCodeToIdeMessage) -> Result<(), String> {
        self.outgoing_tx
            .send(msg)
            .map_err(|e| format!("Failed to send message: {}", e))
    }

    /// 获取连接信息
    pub async fn connection_info(&self) -> ConnectionInfo {
        self.info.lock().await.clone()
    }

    /// 是否已连接
    pub async fn is_connected(&self) -> bool {
        let info = self.info.lock().await;
        matches!(
            info.state,
            ConnectionState::Connected | ConnectionState::Authenticated
        )
    }

    /// 启动 TCP 监听
    pub async fn start_tcp_listener(&self) -> Result<(), String> {
        let addr = format!("127.0.0.1:{}", self.config.tcp_port);
        let listener = TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("Failed to bind TCP listener: {}", e))?;

        tracing::info!("IDE connection listening on {}", addr);

        let info = self.info.clone();
        let incoming_tx = self.incoming_tx.clone();
        let outgoing_rx = self.outgoing_rx.clone();

        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, peer_addr)) => {
                        tracing::info!("IDE connected from {}", peer_addr);
                        {
                            let mut i = info.lock().await;
                            i.state = ConnectionState::Connected;
                            i.connected_at = Some(
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis() as u64,
                            );
                            i.connection_type = Some(ConnectionType::Tcp {
                                host: peer_addr.ip().to_string(),
                                port: peer_addr.port(),
                            });
                        }

                        Self::handle_stream(stream, info.clone(), incoming_tx.clone(), outgoing_rx.clone())
                            .await;

                        {
                            let mut i = info.lock().await;
                            i.state = ConnectionState::Disconnected;
                            i.ide_name = None;
                        }
                        tracing::info!("IDE disconnected from {}", peer_addr);
                    }
                    Err(e) => {
                        tracing::warn!("Failed to accept connection: {}", e);
                    }
                }
            }
        });

        Ok(())
    }

    /// 处理单个连接流
    async fn handle_stream(
        stream: TcpStream,
        info: Arc<Mutex<ConnectionInfo>>,
        incoming_tx: mpsc::UnboundedSender<IdeToSmartCodeMessage>,
        outgoing_rx: Arc<Mutex<mpsc::UnboundedReceiver<SmartCodeToIdeMessage>>>,
    ) {
        let (reader, mut writer) = stream.into_split();
        let mut reader = BufReader::new(reader);

        // 读取任务
        let incoming_tx2 = incoming_tx.clone();
        let info2 = info.clone();
        let read_handle = tokio::spawn(async move {
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) => break, // EOF
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<IdeToSmartCodeMessage>(trimmed) {
                            Ok(msg) => {
                                // 更新握手信息
                                if let IdeToSmartCodeMessage::Handshake {
                                    ref ide_name,
                                    ref ide_version,
                                    ..
                                } = msg
                                {
                                    let mut i = info2.lock().await;
                                    i.ide_name = Some(ide_name.clone());
                                    i.ide_version = Some(ide_version.clone());
                                    i.state = ConnectionState::Authenticated;
                                }
                                {
                                    let mut i = info2.lock().await;
                                    i.last_message_at = Some(
                                        std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .unwrap_or_default()
                                            .as_millis() as u64,
                                    );
                                }
                                let _ = incoming_tx2.send(msg);
                            }
                            Err(e) => {
                                tracing::warn!("Invalid IDE message: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Read error: {}", e);
                        break;
                    }
                }
            }
        });

        // 写入任务
        let write_handle = tokio::spawn(async move {
            let mut rx = outgoing_rx.lock().await;
            while let Some(msg) = rx.recv().await {
                match serde_json::to_string(&msg) {
                    Ok(json) => {
                        let data = format!("{}\n", json);
                        if writer.write_all(data.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to serialize outgoing message: {}", e);
                    }
                }
            }
        });

        // 等待任一任务结束
        tokio::select! {
            _ = read_handle => {},
            _ = write_handle => {},
        }
    }

    /// 下一个序列号
    fn next_seq(&self) -> u64 {
        self.seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// 发送心跳回复
    pub fn send_pong(&self, timestamp: u64) -> Result<(), String> {
        self.send(SmartCodeToIdeMessage::Pong { timestamp })
    }

    /// 发送状态更新
    pub fn send_status(&self, state: SmartCodeState, message: Option<String>) -> Result<(), String> {
        self.send(SmartCodeToIdeMessage::Status { state, message })
    }

    /// 发送 diff 到 IDE
    pub fn send_diff(
        &self,
        file_path: &str,
        diff: &str,
        show_view: bool,
    ) -> Result<(), String> {
        self.send(SmartCodeToIdeMessage::ApplyDiff {
            file_path: file_path.to_string(),
            diff: diff.to_string(),
            show_diff_view: show_view,
        })
    }

    /// 请求 IDE 打开文件
    pub fn open_file(
        &self,
        file_path: &str,
        line: Option<u32>,
        column: Option<u32>,
    ) -> Result<(), String> {
        self.send(SmartCodeToIdeMessage::OpenFile {
            file_path: file_path.to_string(),
            line,
            column,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_connection_config_default() {
        let config = ConnectionConfig::default();
        assert_eq!(config.tcp_port, 7860);
        assert_eq!(config.max_reconnect_attempts, 5);
    }

    #[test]
    fn test_connection_info_default() {
        let info = ConnectionInfo::default();
        assert_eq!(info.state, ConnectionState::Disconnected);
        assert!(info.ide_name.is_none());
    }

    #[tokio::test]
    async fn test_connection_new() {
        let config = ConnectionConfig::default();
        let (conn, _rx) = IdeConnection::new(config);
        assert!(!conn.is_connected().await);
    }

    #[tokio::test]
    async fn test_send_messages() {
        let config = ConnectionConfig::default();
        let (conn, _rx) = IdeConnection::new(config);

        // Messages queue even when disconnected
        assert!(conn
            .send_status(SmartCodeState::Idle, None)
            .is_ok());
        assert!(conn.send_pong(12345).is_ok());
    }
}
