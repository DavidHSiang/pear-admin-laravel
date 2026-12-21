use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Pear {
    /// Comma-separated built-in plugins, in registration order.
    #[env("PEAR_PLUGINS")]
    pub plugins: Option<String>,
}

impl Pear {
    pub fn enabled(&self, name: &str) -> bool {
        self.plugins
            .as_deref()
            .is_some_and(|list| list.split(',').any(|item| item.trim() == name))
    }
}
