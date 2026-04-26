//! 双向消息队列
//!
//! 管理 bridge 远程会话中的双向消息传递，
//! 支持优先级、持久化、重试等功能。
//!
//! 对标 CC: `bridge/messaging.ts`

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 消息优先级
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MessagePriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// 消息状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageStatus {
    Pending,
    Sent,
    Delivered,
    Failed,
}

/// 队列中的消息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuedMessage {
    /// 消息 ID
    pub id: String,
    /// 消息内容
    pub payload: serde_json::Value,
    /// 优先级
    pub priority: MessagePriority,
    /// 状态
    pub status: MessageStatus,
    /// 创建时间（毫秒）
    pub created_at: u64,
    /// 最后重试时间
    pub last_attempt: Option<u64>,
    /// 重试次数
    pub retry_count: u32,
    /// 最大重试次数
    pub max_retries: u32,
}

impl QueuedMessage {
    pub fn new(id: impl Into<String>, payload: serde_json::Value) -> Self {
        Self {
            id: id.into(),
            payload,
            priority: MessagePriority::Normal,
            status: MessageStatus::Pending,
            created_at: now_ms(),
            last_attempt: None,
            retry_count: 0,
            max_retries: 3,
        }
    }

    pub fn with_priority(mut self, priority: MessagePriority) -> Self {
        self.priority = priority;
        self
    }

    /// 是否可以重试
    pub fn can_retry(&self) -> bool {
        self.retry_count < self.max_retries
    }

    /// 标记为发送中
    pub fn mark_sent(&mut self) {
        self.status = MessageStatus::Sent;
        self.last_attempt = Some(now_ms());
        self.retry_count += 1;
    }

    /// 标记为已送达
    pub fn mark_delivered(&mut self) {
        self.status = MessageStatus::Delivered;
    }

    /// 标记为失败
    pub fn mark_failed(&mut self) {
        self.status = MessageStatus::Failed;
    }
}

/// 双向消息队列
pub struct MessageQueue {
    /// 出站队列（SmartCode → 远程）
    outbound: VecDeque<QueuedMessage>,
    /// 入站队列（远程 → SmartCode）
    inbound: VecDeque<QueuedMessage>,
    /// 最大队列大小
    max_size: usize,
    /// 已处理的消息 ID
    processed_ids: Vec<String>,
}

impl MessageQueue {
    pub fn new(max_size: usize) -> Self {
        Self {
            outbound: VecDeque::new(),
            inbound: VecDeque::new(),
            max_size,
            processed_ids: Vec::new(),
        }
    }

    /// 入队出站消息（按优先级排序插入）
    pub fn enqueue_outbound(&mut self, msg: QueuedMessage) -> Result<(), String> {
        if self.outbound.len() >= self.max_size {
            return Err("Outbound queue is full".to_string());
        }
        // 找到合适的插入位置（高优先级在前）
        let pos = self
            .outbound
            .iter()
            .position(|m| m.priority < msg.priority)
            .unwrap_or(self.outbound.len());
        self.outbound.insert(pos, msg);
        Ok(())
    }

    /// 入队入站消息
    pub fn enqueue_inbound(&mut self, msg: QueuedMessage) -> Result<(), String> {
        if self.inbound.len() >= self.max_size {
            return Err("Inbound queue is full".to_string());
        }
        // 去重
        if self.processed_ids.contains(&msg.id) {
            return Ok(());
        }
        self.inbound.push_back(msg);
        Ok(())
    }

    /// 获取下一个待发送的出站消息
    pub fn next_outbound(&mut self) -> Option<&mut QueuedMessage> {
        self.outbound
            .iter_mut()
            .find(|m| m.status == MessageStatus::Pending || (m.status == MessageStatus::Failed && m.can_retry()))
    }

    /// 弹出所有待发送的出站消息（批量发送用）
    pub fn drain_outbound(&mut self, limit: usize) -> Vec<QueuedMessage> {
        let mut batch = Vec::new();
        let mut indices = Vec::new();

        for (i, msg) in self.outbound.iter().enumerate() {
            if batch.len() >= limit {
                break;
            }
            if msg.status == MessageStatus::Pending {
                indices.push(i);
            }
        }

        // 从后往前移除，避免索引偏移
        for &i in indices.iter().rev() {
            batch.push(self.outbound.remove(i).unwrap());
        }
        batch.reverse();
        batch
    }

    /// 弹出下一个入站消息
    pub fn dequeue_inbound(&mut self) -> Option<QueuedMessage> {
        let msg = self.inbound.pop_front()?;
        self.processed_ids.push(msg.id.clone());
        // 保持 processed_ids 不超过 1000
        if self.processed_ids.len() > 1000 {
            self.processed_ids.drain(0..500);
        }
        Some(msg)
    }

    /// 确认消息送达
    pub fn ack(&mut self, message_id: &str) {
        if let Some(msg) = self.outbound.iter_mut().find(|m| m.id == message_id) {
            msg.mark_delivered();
        }
    }

    /// 清理已送达的消息
    pub fn cleanup(&mut self) {
        self.outbound.retain(|m| m.status != MessageStatus::Delivered);
    }

    /// 队列统计
    pub fn stats(&self) -> QueueStats {
        QueueStats {
            outbound_pending: self.outbound.iter().filter(|m| m.status == MessageStatus::Pending).count(),
            outbound_total: self.outbound.len(),
            inbound_total: self.inbound.len(),
        }
    }
}

/// 队列统计
#[derive(Debug, Clone)]
pub struct QueueStats {
    pub outbound_pending: usize,
    pub outbound_total: usize,
    pub inbound_total: usize,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_message_creation() {
        let msg = QueuedMessage::new("msg-1", json!({"text": "hello"}));
        assert_eq!(msg.id, "msg-1");
        assert_eq!(msg.priority, MessagePriority::Normal);
        assert_eq!(msg.status, MessageStatus::Pending);
        assert_eq!(msg.retry_count, 0);
        assert!(msg.can_retry());
    }

    #[test]
    fn test_priority_ordering() {
        assert!(MessagePriority::Critical > MessagePriority::High);
        assert!(MessagePriority::High > MessagePriority::Normal);
        assert!(MessagePriority::Normal > MessagePriority::Low);
    }

    #[test]
    fn test_queue_outbound_priority() {
        let mut q = MessageQueue::new(100);
        q.enqueue_outbound(QueuedMessage::new("low", json!({})).with_priority(MessagePriority::Low))
            .unwrap();
        q.enqueue_outbound(QueuedMessage::new("high", json!({})).with_priority(MessagePriority::High))
            .unwrap();
        q.enqueue_outbound(QueuedMessage::new("normal", json!({})).with_priority(MessagePriority::Normal))
            .unwrap();

        // High should be first
        let batch = q.drain_outbound(3);
        assert_eq!(batch[0].id, "high");
        assert_eq!(batch[1].id, "normal");
        assert_eq!(batch[2].id, "low");
    }

    #[test]
    fn test_queue_inbound_dedup() {
        let mut q = MessageQueue::new(100);
        q.enqueue_inbound(QueuedMessage::new("msg-1", json!({}))).unwrap();
        let msg = q.dequeue_inbound().unwrap();
        assert_eq!(msg.id, "msg-1");

        // Re-enqueue same ID should be deduplicated
        q.enqueue_inbound(QueuedMessage::new("msg-1", json!({}))).unwrap();
        assert!(q.dequeue_inbound().is_none());
    }

    #[test]
    fn test_queue_full() {
        let mut q = MessageQueue::new(2);
        q.enqueue_outbound(QueuedMessage::new("1", json!({}))).unwrap();
        q.enqueue_outbound(QueuedMessage::new("2", json!({}))).unwrap();
        assert!(q.enqueue_outbound(QueuedMessage::new("3", json!({}))).is_err());
    }

    #[test]
    fn test_ack_and_cleanup() {
        let mut q = MessageQueue::new(100);
        q.enqueue_outbound(QueuedMessage::new("msg-1", json!({}))).unwrap();
        q.ack("msg-1");
        assert_eq!(q.outbound.len(), 1);
        q.cleanup();
        assert_eq!(q.outbound.len(), 0);
    }
}
