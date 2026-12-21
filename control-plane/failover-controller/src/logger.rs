use opentelemetry::trace::TracerProvider as _;
use opentelemetry::KeyValue;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

fn build_otlp_provider(service_name: &str) -> Option<SdkTracerProvider> {
    let endpoint = std::env::var("OTLP_ENDPOINT").ok()?;

    let exporter = opentelemetry_otlp::SpanExporter::builder()
        .with_tonic()
        .with_endpoint(endpoint)
        .build()
        .ok()?;

    let resource = opentelemetry_sdk::Resource::builder_empty()
        .with_attribute(KeyValue::new(
            opentelemetry_semantic_conventions::resource::SERVICE_NAME,
            service_name.to_string(),
        ))
        .build();

    let provider = SdkTracerProvider::builder()
        .with_resource(resource)
        .with_batch_exporter(exporter)
        .build();

    Some(provider)
}

pub fn init_logger() -> shared::db_log_layer::LogReceiver {
    init_logger_with_service(env!("CARGO_PKG_NAME"))
}

pub fn init_logger_with_service(service_name: &'static str) -> shared::db_log_layer::LogReceiver {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let fmt_layer = fmt::layer().with_target(false).with_thread_ids(true);
    let (db_layer, db_receiver) = shared::db_log_layer::DbLogLayer::new(service_name);

    let registry = tracing_subscriber::registry()
        .with(filter)
        .with(fmt_layer)
        .with(db_layer);

    match build_otlp_provider(service_name) {
        Some(provider) => {
            let tracer = provider.tracer(service_name);
            let otel_layer = tracing_opentelemetry::layer().with_tracer(tracer);
            registry.with(otel_layer).init();
            tracing::info!(service = service_name, "OpenTelemetry tracing enabled");
        }
        None => {
            registry.init();
        }
    }

    db_receiver
}

#[macro_export]
macro_rules! log_info {
    ($module:expr, $desc:expr) => {
        ::tracing::info!(
            module = %$module,
            location = %concat!(file!(), ":", line!()),
            "{}",
            $desc
        )
    };
}

#[macro_export]
macro_rules! log_warn {
    ($module:expr, $desc:expr) => {
        ::tracing::warn!(
            module = %$module,
            location = %concat!(file!(), ":", line!()),
            "{}",
            $desc
        )
    };
}

#[macro_export]
macro_rules! log_error {
    ($module:expr, $desc:expr) => {
        ::tracing::error!(
            module = %$module,
            location = %concat!(file!(), ":", line!()),
            "{}",
            $desc
        )
    };
}

#[macro_export]
macro_rules! log_debug {
    ($module:expr, $desc:expr) => {
        ::tracing::debug!(
            module = %$module,
            location = %concat!(file!(), ":", line!()),
            "{}",
            $desc
        )
    };
}
