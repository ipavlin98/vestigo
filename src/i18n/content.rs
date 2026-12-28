use super::{Language, SPACE, group_digits};

const SECONDS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
const ESTIMATE_ROUNDING: usize = 100;

impl Language {
    pub(crate) fn at_least(self, count: usize) -> String {
        let matches = self.matches(count);
        match matches.rsplit_once(SPACE) {
            Some((number, word)) => format!("{number}+{SPACE}{word}"),
            None => matches,
        }
    }

    pub(crate) fn duration(self, seconds: u64) -> String {
        let minutes = seconds.div_ceil(SECONDS_PER_MINUTE);
        let (second, minute, hour) = match self {
            Self::English => ("s", "min", "h"),
            Self::Russian => ("с", "мин", "ч"),
            Self::SimplifiedChinese => ("秒", "分钟", "小时"),
        };
        match (seconds < SECONDS_PER_MINUTE, minutes.div_euclid(MINUTES_PER_HOUR)) {
            (true, _) => format!("{seconds}{SPACE}{second}"),
            (false, 0) => format!("{minutes}{SPACE}{minute}"),
            (false, hours) => format!("{hours}{SPACE}{hour} {}{SPACE}{minute}", minutes % MINUTES_PER_HOUR),
        }
    }

    fn files(self, count: usize) -> String {
        self.count(count, ["file", "files"], ["файл", "файла", "файлов"], "个文件")
    }

    pub(crate) fn content_progress(self, percent: usize) -> String {
        match self {
            Self::English => format!("reading file contents: {percent}{SPACE}%"),
            Self::Russian => format!("индексация содержимого: {percent}{SPACE}%"),
            Self::SimplifiedChinese => format!("正在为文件内容建立索引：{percent}%"),
        }
    }

    pub(crate) fn content_estimate(self, files: usize, text: u64, cache: u64, seconds: (u64, u64)) -> String {
        let files = self.files(files / ESTIMATE_ROUNDING * ESTIMATE_ROUNDING);
        let (text, cache) = (self.size(text), self.size(cache));
        let (fastest, slowest) = (self.duration(seconds.0), self.duration(seconds.1));
        match self {
            Self::English => format!(
                "About {files} ({text} of text) will be read. The cache will take about {cache}, the first indexing \
                 runs in the background for {fastest} to {slowest} and keeps the processor and the disk busy"
            ),
            Self::Russian => format!(
                "Будет прочитано ≈ {files} (≈ {text} текста). Кэш займёт ≈ {cache}, первая индексация в фоне — \
                 от {fastest} до {slowest}, процессор и диск будут заняты"
            ),
            Self::SimplifiedChinese => format!(
                "将读取约 {files}（约 {text} 文本），预计占用 {cache} 缓存。首次建立索引会在后台运行 {fastest} 至 {slowest}，期间会使用 CPU 和磁盘"
            ),
        }
    }

    pub(crate) fn content_building(self, done: usize, total: usize, left: Option<u64>) -> String {
        let (done, total) = (group_digits(done), self.files(total));
        let left = left.map(|seconds| self.duration(seconds));
        match (self, left) {
            (Self::English, Some(left)) => format!("Indexing: {done} of {total}, about {left} left"),
            (Self::English, None) => format!("Indexing: {done} of {total}"),
            (Self::Russian, Some(left)) => format!("Индексация: {done} из {total}, осталось ≈ {left}"),
            (Self::Russian, None) => format!("Индексация: {done} из {total}"),
            (Self::SimplifiedChinese, Some(left)) => {
                format!("正在建立索引：已处理 {done}，共 {total}，预计还需 {left}")
            }
            (Self::SimplifiedChinese, None) => format!("正在建立索引：已处理 {done}，共 {total}"),
        }
    }

    pub(crate) fn content_ready(self, files: usize, cache: u64, built: u64) -> String {
        let (files, cache) = (self.files(files), self.size(cache));
        let mut parts = match self {
            Self::English => vec![files, format!("{cache} on disk")],
            Self::Russian => vec![files, format!("{cache} на диске")],
            Self::SimplifiedChinese => vec![files, format!("占用 {cache} 磁盘空间")],
        };
        if built > 0 {
            let built = self.duration(built);
            parts.push(match self {
                Self::English => format!("built in {built}"),
                Self::Russian => format!("построено за {built}"),
                Self::SimplifiedChinese => format!("用时 {built}"),
            });
        }
        parts.join(" · ")
    }

    pub(crate) fn content_unread(self, reasons: &[(usize, &str)]) -> String {
        if reasons.is_empty() {
            return String::new();
        }
        let reasons: Vec<String> =
            reasons.iter().map(|&(count, reason)| format!("{reason} — {}", group_digits(count))).collect();
        let reasons = reasons.join(", ");
        match self {
            Self::English => format!("Not read: {reasons}"),
            Self::Russian => format!("Не прочитано: {reasons}"),
            Self::SimplifiedChinese => format!("未读取：{reasons}"),
        }
    }

    pub(crate) fn content_cache_kept(self, cache: u64) -> String {
        let cache = self.size(cache);
        match self {
            Self::English => format!("{cache}. After deleting it the index is built again"),
            Self::Russian => format!("{cache}. После удаления индекс будет построен заново"),
            Self::SimplifiedChinese => format!("{cache}。删除后会重建索引"),
        }
    }

    pub(crate) fn content_cache_idle(self, cache: u64) -> String {
        let cache = self.size(cache);
        match self {
            Self::English => {
                format!(
                    "Content search is off, the cache takes {cache} and is no longer updated. Delete it if it's not needed"
                )
            }
            Self::Russian => format!(
                "Поиск по содержимому выключен, кэш занимает {cache} и больше не обновляется. Удалите его, если он не нужен"
            ),
            Self::SimplifiedChinese => format!("全文搜索已关闭。缓存占用 {cache}，目前不再更新。可以删除不需要的缓存"),
        }
    }
}
