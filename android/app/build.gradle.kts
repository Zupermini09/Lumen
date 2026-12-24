plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

/** The same version as the desktop app: the first one in Cargo.toml. */
val lumenVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml")).asText
    .map { text -> Regex("^version = \"(.*)\"", RegexOption.MULTILINE).find(text)!!.groupValues[1] }.get()

/** Must fit the Rust half of the certificate check, or it crashes. */
val verifierVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.lock")).asText
    .map { text -> Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"(.*)\"").find(text)!!.groupValues[1] }.get()

android {
    namespace = "io.github.zupermini09.lumen"
    compileSdk = 36
    defaultConfig {
        applicationId = "io.github.zupermini09.lumen"
        minSdk = 26
        targetSdk = 36
        versionName = lumenVersion
        versionCode = lumenVersion.split(".").fold(0) { all, part -> all * 100 + part.toInt() }
    }
    buildFeatures { compose = true; buildConfig = true }
    sourceSets["main"].kotlin.directories.add("src/generated/kotlin")
    // The fonts of the desktop app.
    sourceSets["main"].assets.directories.add("../../assets/fonts")
    val keys = System.getenv("LUMEN_KEYSTORE")
    if (keys != null) signingConfigs.create("lumen") {
        storeFile = file(keys)
        storePassword = System.getenv("LUMEN_KEYSTORE_PASSWORD")
        keyAlias = "lumen"
        keyPassword = System.getenv("LUMEN_KEYSTORE_PASSWORD")
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "rules.pro")
            // Without a key of our own it is good for trying out, not for giving away.
            signingConfig = signingConfigs.getByName(if (keys != null) "lumen" else "debug")
        }
    }
    packaging { resources.excludes += setOf("META-INF/{AL2.0,LGPL2.1}", "DebugProbesKt.bin") }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended:1.7.8")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-exoplayer-hls:1.8.0")
    implementation("androidx.media3:media3-session:1.8.0")
    implementation("androidx.media3:media3-ui:1.8.0")
    implementation("io.coil-kt.coil3:coil-compose:3.3.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.3.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("org.rustls:rustls-platform-verifier:$verifierVersion")
}
