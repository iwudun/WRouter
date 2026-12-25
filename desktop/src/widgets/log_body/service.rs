use super::*;

// ---------------------------------------------------------------------------
// 后台解析服务
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(super) enum LogBodyRequest {
    Format {
        key: String,
        body: Box<RequestLogBody>,
    },
    Children {
        key: String,
        path: String,
        limit: usize,
    },
    ExpandAll {
        key: String,
    },
    StringAt {
        key: String,
        path: String,
    },
    Filter {
        key: String,
        query: String,
    },
    /// 清空解析缓存：只在切换详情或空闲回收时发送，不产出回包。
    ClearCache,
}

#[derive(Debug)]
pub(super) enum LogBodyResponse {
    Formatted {
        key: String,
        meta: LogBodyViewMeta,
    },
    Children {
        key: String,
        path: String,
        limit: usize,
        batch: LogBodyChildrenBatch,
    },
    ExpandedAll {
        key: String,
        result: LogBodyExpandAllResult,
    },
    String {
        key: String,
        path: String,
        result: LogBodyStringResult,
    },
    Filtered {
        key: String,
        query: String,
        result: LogBodyFilterResult,
    },
}

pub(super) fn compute(
    cache: &mut LogBodyCache,
    request: LogBodyRequest,
) -> Option<LogBodyResponse> {
    let response = match request {
        LogBodyRequest::ClearCache => {
            cache.clear();
            return None;
        }
        LogBodyRequest::Format { key, body } => {
            let view = cache.format(&key, Some(&body));
            LogBodyResponse::Formatted {
                key,
                meta: LogBodyViewMeta {
                    text: view.text,
                    root: view.root,
                    initial_expanded: view.initial_expanded,
                },
            }
        }
        LogBodyRequest::Children { key, path, limit } => {
            let batch = cache.children_limit(&key, &path, limit);
            LogBodyResponse::Children {
                key,
                path,
                limit,
                batch,
            }
        }
        LogBodyRequest::ExpandAll { key } => LogBodyResponse::ExpandedAll {
            result: cache.expand_all(&key),
            key,
        },
        LogBodyRequest::StringAt { key, path } => {
            let result = cache.string_at(&key, &path);
            LogBodyResponse::String { key, path, result }
        }
        LogBodyRequest::Filter { key, query } => {
            let result = cache.filter(&key, &query);
            LogBodyResponse::Filtered { key, query, result }
        }
    };
    Some(response)
}

/// 正文解析服务：`Sync` 模式（测试夹具，调用即算）或常驻工作线程（生产，完成后
/// 经 `Waker` 唤醒主循环）。结果按内容键缓存在缓存持有者内（LRU）。
pub struct LogBodyService {
    responses: Arc<Mutex<Vec<LogBodyResponse>>>,
    sender: Option<Sender<LogBodyRequest>>,
    cache: Option<LogBodyCache>,
    worker: Option<JoinHandle<()>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Default for LogBodyService {
    fn default() -> Self {
        Self::sync()
    }
}

impl Drop for LogBodyService {
    fn drop(&mut self) {
        // 断开通道让工作线程退出并等待收尾（不残留后台线程）。
        self.sender = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl std::fmt::Debug for LogBodyService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LogBodyService")
            .field("sync", &self.is_sync())
            .finish()
    }
}

impl LogBodyService {
    /// 同步模式（测试夹具与无窗口环境）：不发线程，调用即产生响应。
    pub fn sync() -> Self {
        Self {
            responses: Arc::new(Mutex::new(Vec::new())),
            sender: None,
            cache: Some(LogBodyCache::new(12)),
            worker: None,
            waker: Arc::new(Mutex::new(None)),
        }
    }

    /// 后台线程模式（生产）：常驻工作线程 + 通道 + Waker。
    pub fn with_worker() -> Self {
        let (tx, rx): (Sender<LogBodyRequest>, Receiver<LogBodyRequest>) = mpsc::channel();
        let responses = Arc::new(Mutex::new(Vec::<LogBodyResponse>::new()));
        let waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let thread_responses = responses.clone();
        let thread_waker = waker.clone();
        let worker = std::thread::Builder::new()
            .name("wrouter-log-body".to_owned())
            .spawn(move || {
                let mut cache = LogBodyCache::new(4);
                while let Ok(request) = rx.recv() {
                    let Some(response) = compute(&mut cache, request) else {
                        continue;
                    };
                    if let Ok(mut queue) = thread_responses.lock() {
                        queue.push(response);
                    }
                    let wake = thread_waker.lock().ok().and_then(|slot| slot.clone());
                    if let Some(waker) = wake {
                        waker.wake();
                    }
                }
            })
            .ok();
        Self {
            responses,
            sender: Some(tx),
            cache: None,
            worker,
            waker,
        }
    }

    pub fn is_sync(&self) -> bool {
        self.sender.is_none()
    }

    /// 安装主循环 Waker（幂等；首次安装后工作线程的结果才会唤醒界面）。
    pub fn install_waker(&self, waker: Waker) {
        if let Ok(mut slot) = self.waker.lock()
            && slot.is_none()
        {
            *slot = Some(waker);
        }
    }

    pub(super) fn request(&mut self, request: LogBodyRequest) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(request);
            return;
        }
        if let Some(cache) = self.cache.as_mut()
            && let Some(response) = compute(cache, request)
            && let Ok(mut queue) = self.responses.lock()
        {
            queue.push(response);
        }
    }

    /// 清空解析缓存（同步模式立即清空；后台模式交给工作线程处理）。
    pub fn clear_cache(&mut self) {
        self.request(LogBodyRequest::ClearCache);
    }

    pub(super) fn drain(&mut self) -> Vec<LogBodyResponse> {
        self.responses
            .lock()
            .map(|mut queue| std::mem::take(&mut *queue))
            .unwrap_or_default()
    }
}
