# Called by name from Rust, or looked up by name.
-keep class com.sun.jna.** { *; }
-keep class io.github.zupermini09.lumen.core.** { *; }
-keep class io.github.zupermini09.lumen.Native { *; }
-keep class org.rustls.platformverifier.** { *; }
-dontwarn java.awt.**
