//! What Android needs before anything else: its log, and its certificate check.

use jni::objects::{JClass, JObject};
use jni::{Env, EnvUnowned};

/// `io.github.zupermini09.lumen.Native.start(context)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_zupermini09_lumen_Native_start<'l>(mut env: EnvUnowned<'l>, _class: JClass<'l>, context: JObject<'l>) {
    let config = android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("lumen");
    android_logger::init_once(config.format(|out, record| std::fmt::Write::write_str(out, &lumen_core::redact(&record.args().to_string()))));
    let start = |env: &mut Env<'l>| rustls_platform_verifier::android::init_with_env(env, context);
    env.with_env(start).resolve::<jni::errors::LogErrorAndDefault>();
}
