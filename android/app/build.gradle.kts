plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "io.github.bttglc.omatodo"
    compileSdk = 37
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "io.github.bttglc.omatodo"
        minSdk = 29
        targetSdk = 36
        versionCode = System.getenv("OMATODO_VERSION_CODE")?.toIntOrNull() ?: 1
        versionName = System.getenv("OMATODO_VERSION_NAME")?.takeIf { it.isNotBlank() } ?: "0.1.0"
        ndk {
            abiFilters += "arm64-v8a"
        }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // Steps that only scripts run (tools/e2e/phone_sync.py, the monkey check).
        testInstrumentationRunnerArguments["notAnnotation"] = "io.github.bttglc.omatodo.ScriptOnly"
        manifestPlaceholders["appLabel"] = "omatodo"
    }

    val debugSuffix = System.getenv("OMATODO_APP_ID_SUFFIX")?.takeIf { it.isNotBlank() }

    val releaseKeystore = System.getenv("OMATODO_KEYSTORE")?.takeIf { it.isNotBlank() }
    if (releaseKeystore != null) {
        signingConfigs {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("OMATODO_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("OMATODO_KEY_ALIAS")
                keyPassword = System.getenv("OMATODO_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            if (debugSuffix != null) {
                applicationIdSuffix = debugSuffix
                manifestPlaceholders["appLabel"] = "omatodo dev"
            }
        }
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.0")
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    testImplementation("junit:junit:4.13.2")

    androidTestImplementation(composeBom)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.uiautomator:uiautomator:2.4.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}

// The core (Rust) is built for the phone and its Kotlin bindings written before every build.
val buildRust by tasks.registering(Exec::class) {
    workingDir = rootDir.parentFile
    commandLine("tools/android/build-rust.sh")
}
tasks.named("preBuild") { dependsOn(buildRust) }
