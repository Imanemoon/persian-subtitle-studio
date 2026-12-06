//! Types for SubSource operations — inputs, outputs, and configuration.

/// تنظیمات اجرای batch download
///
/// SubSource از تنظیمات شبکه‌ای سیستم‌عامل استفاده می‌کند.
/// کاربران می‌توانند از VPN خارجی برای تغییر مسیر شبکه استفاده کنند.
#[derive(Debug, Clone)]
pub struct BatchOptions {
    /// مسیر directory حاوی فایل‌های ویدیویی
    pub directory: String,

    /// API key برای SubSource
    pub api_key: String,

    /// حداکثر تعداد نتایج برای هر ویدیو [1..10]
    pub top: u8,

    /// رد کردن فایل‌هایی که زیرنویس فارسی دارند
    pub skip_existing: bool,

    /// عدم جستجو در زیرپوشه‌ها
    pub no_recursive: bool,

    /// شبیه‌سازی (بدون دانلود واقعی)
    pub dry_run: bool,

    /// حذف تبلیغات از زیرنویس‌های فارسی
    pub clean_ads: bool,
}

impl Default for BatchOptions {
    fn default() -> Self {
        Self {
            directory: String::new(),
            api_key: String::new(),
            top: 1,
            skip_existing: true,
            no_recursive: false,
            dry_run: false,
            clean_ads: true,
        }
    }
}

impl BatchOptions {
    /// اعتبارسنجی تنظیمات — کلید API اختیاری است؛ خالی = دانلود ناشناس.
    pub fn validate(&self) -> Result<(), String> {
        if self.directory.trim().is_empty() {
            return Err("directory خالی است".into());
        }

        if self.top == 0 || self.top > 10 {
            return Err("top باید بین 1 تا 10 باشد".into());
        }

        Ok(())
    }

    /// تبدیل به آرگومان‌های CLI — `--api-key` فقط با کلید واقعی ارسال می‌شود؛
    /// خالی بودن کلید یعنی اجرای ناشناس بدون آن آرگومان.
    pub fn to_cli_args(&self) -> Vec<String> {
        let mut args = vec![
            "--directory".to_string(),
            self.directory.clone(),
            "--top".to_string(),
            self.top.to_string(),
            "--lang".to_string(),
            "fa".to_string(),
        ];

        let key = self.api_key.trim();
        if !key.is_empty() {
            args.push("--api-key".to_string());
            args.push(key.to_string());
        }

        if self.skip_existing {
            args.push("--skip-existing".to_string());
        }

        if self.no_recursive {
            args.push("--no-recursive".to_string());
        }

        if self.dry_run {
            args.push("--dry-run".to_string());
        }

        if self.clean_ads {
            args.push("--clean-ads".to_string());
        }

        args
    }
}

/// نتیجه اجرای batch operation
#[derive(Debug, Clone)]
pub struct BatchResult {
    /// کد خروج CLI (0 = موفقیت)
    pub exit_code: i32,

    /// خروجی stdout
    pub stdout: String,

    /// خروجی stderr
    pub stderr: String,

    /// آیا عملیات موفق بود؟
    pub success: bool,

    /// زمان اجرا (ثانیه)
    pub duration_secs: f64,
}

impl BatchResult {
    /// ایجاد نتیجه موفق
    pub fn success(stdout: String, stderr: String, duration_secs: f64) -> Self {
        Self {
            exit_code: 0,
            stdout,
            stderr,
            success: true,
            duration_secs,
        }
    }

    /// ایجاد نتیجه ناموفق
    pub fn failure(exit_code: i32, stdout: String, stderr: String, duration_secs: f64) -> Self {
        Self {
            exit_code,
            stdout,
            stderr,
            success: false,
            duration_secs,
        }
    }

    /// آیا خطایی رخ داد که نشان‌دهنده مشکل احراز هویت است؟
    pub fn is_auth_error(&self) -> bool {
        let combined = format!("{} {}", self.stdout, self.stderr).to_lowercase();
        combined.contains("api key")
            || combined.contains("unauthorized")
            || combined.contains("authentication")
            || combined.contains("401")
    }

    /// آیا خطایی رخ داد که نشان‌دهنده مشکل شبکه است؟
    pub fn is_network_error(&self) -> bool {
        let combined = format!("{} {}", self.stdout, self.stderr).to_lowercase();
        combined.contains("network")
            || combined.contains("connection")
            || combined.contains("timeout")
            || combined.contains("dns")
    }

    /// تعداد دانلود موفق از بلوک آمار CLI — `None` یعنی آمار قابل‌خواندن نبود.
    pub fn downloaded_count(&self) -> Option<u64> {
        self.stdout.lines().find_map(|line| {
            let rest = line.trim().strip_prefix("Downloaded:")?;
            rest.trim().parse::<u64>().ok()
        })
    }

    /// CLI با exit code صفر هم می‌تواند همهٔ درخواست‌ها را 401 کرده باشد.
    /// فقط وقتی این را «شکست احراز هویت» می‌دانیم که خروجی خطای auth داشته
    /// باشد و هیچ دانلودی ثبت نشده باشد — موفقیت جزئی را خراب نمی‌کنیم.
    pub fn is_silent_auth_failure(&self) -> bool {
        self.success
            && self.stdout.contains("[ERROR]")
            && self.is_auth_error()
            && self.downloaded_count() == Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_options_validation() {
        let mut opts = BatchOptions::default();
        assert!(opts.validate().is_err()); // directory خالی

        // کلید API اختیاری است — خالی = تلاش ناشناس (سرویس ممکن است 401 بدهد)
        opts.directory = "/tmp/test".into();
        assert!(
            opts.validate().is_ok(),
            "کلید خالی نباید اعتبارسنجی را رد کند"
        );

        opts.api_key = "test-key".into();
        assert!(opts.validate().is_ok());

        opts.top = 0;
        assert!(opts.validate().is_err()); // top نامعتبر

        opts.top = 11;
        assert!(opts.validate().is_err());

        opts.top = 5;
        assert!(opts.validate().is_ok());
    }

    /// کلید خالی → آرگومان --api-key اصلاً ارسال نمی‌شود (اجرای ناشناس).
    #[test]
    fn empty_api_key_omits_arg_entirely() {
        let opts = BatchOptions {
            directory: "/videos".into(),
            api_key: "   ".into(),
            top: 1,
            ..Default::default()
        };
        let args = opts.to_cli_args();
        assert!(
            !args.iter().any(|a| a == "--api-key"),
            "کلید خالی نباید به CLI برسد: {args:?}"
        );
        let opts = BatchOptions {
            directory: "/videos".into(),
            api_key: "".into(),
            top: 1,
            ..Default::default()
        };
        let args = opts.to_cli_args();
        assert!(!args.iter().any(|a| a == "--api-key"));
    }

    #[test]
    fn batch_options_to_cli_args() {
        let opts = BatchOptions {
            directory: "/videos".into(),
            api_key: "secret".into(),
            top: 3,
            skip_existing: true,
            no_recursive: true,
            dry_run: true,
            clean_ads: false,
        };

        let args = opts.to_cli_args();
        assert!(args.contains(&"--directory".to_string()));
        assert!(args.contains(&"/videos".to_string()));
        assert!(args.contains(&"--api-key".to_string()));
        assert!(args.contains(&"secret".to_string()));
        assert!(args.contains(&"--top".to_string()));
        assert!(args.contains(&"3".to_string()));
        assert!(args.contains(&"--skip-existing".to_string()));
        assert!(args.contains(&"--no-recursive".to_string()));
        assert!(args.contains(&"--dry-run".to_string()));
        assert!(!args.contains(&"--clean-ads".to_string()));
        // بدون --connect، --proxy، --worker
        assert!(!args.contains(&"--connect".to_string()));
        assert!(!args.contains(&"--proxy".to_string()));
        assert!(!args.contains(&"--worker".to_string()));
    }

    #[test]
    fn batch_result_error_detection() {
        let auth_err = BatchResult::failure(1, "".into(), "Error: Invalid API key".into(), 1.0);
        assert!(auth_err.is_auth_error());
        assert!(!auth_err.is_network_error());

        let net_err = BatchResult::failure(1, "".into(), "Error: Connection timeout".into(), 5.0);
        assert!(!net_err.is_auth_error());
        assert!(net_err.is_network_error());

        let success = BatchResult::success("Downloaded 5 files".into(), "".into(), 10.0);
        assert!(!success.is_auth_error());
        assert!(!success.is_network_error());
    }

    #[test]
    fn silent_auth_failure_with_zero_downloads_is_detected() {
        let output = "\
[FILE] Processing: Show.S01E02.mkv
  [SEARCH] Searching: 'Show'
  [ERROR] HTTP status client error (401 Unauthorized) for url (https://api.subsource.net/x)

[STATS] FINAL STATISTICS
  Scanned:    1
  Found:      0
  Downloaded: 0
  Skipped:    0
  Errors:     1
";
        let result = BatchResult::success(output.into(), "".into(), 2.0);
        assert_eq!(result.downloaded_count(), Some(0));
        assert!(result.is_silent_auth_failure());

        // موفقیت جزئی (یک دانلود + یک خطای auth) موفقیت را خراب نمی‌کند
        let partial = output.replace("Downloaded: 0", "Downloaded: 1");
        let partial = BatchResult::success(partial, "".into(), 2.0);
        assert_eq!(partial.downloaded_count(), Some(1));
        assert!(!partial.is_silent_auth_failure());

        // خروجی بدون بلوک آمار = حدس نمی‌زنیم
        let no_stats = BatchResult::success("[ERROR] 401 Unauthorized".into(), "".into(), 1.0);
        assert_eq!(no_stats.downloaded_count(), None);
        assert!(!no_stats.is_silent_auth_failure());
    }

    #[test]
    fn api_key_included_in_args_but_not_logged() {
        let opts = BatchOptions {
            directory: "/videos".into(),
            api_key: "secret-key-12345".into(),
            top: 1,
            ..Default::default()
        };

        let args = opts.to_cli_args();
        // API key باید در args باشد (برای CLI)
        assert!(args.contains(&"secret-key-12345".to_string()));

        // اما در لاگ‌ها باید redacted شود (این مسئولیت CLI adapter است)
        // این تست فقط تأیید می‌کند که args صحیح تولید می‌شود
    }
}
