plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.nocturne.app"
    compileSdk = 35
    // NDK r30 (clang 21) matches the prebuilt Skia used by slint/skia-safe, which
    // references libc++'s __hash_memory. Older NDKs (e.g. r27) lack that symbol,
    // causing a dlopen UnsatisfiedLinkError at startup.
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "com.nocturne.app"
        minSdk = 28
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"

        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    signingConfigs {
        create("release") {
            val keystoreFile = rootProject.file("nocturne-release.keystore")
            if (keystoreFile.exists()) {
                storeFile = keystoreFile
                storePassword = System.getenv("NOCTURNE_KEYSTORE_PASS") ?: "nocturne-sideload-key"
                keyAlias = System.getenv("NOCTURNE_KEY_ALIAS") ?: "nocturne-release"
                keyPassword = System.getenv("NOCTURNE_KEY_PASS") ?: "nocturne-sideload-key"
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isShrinkResources = false
            signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    sourceSets {
        getByName("main") {
            jniLibs.srcDirs("src/main/jniLibs")
        }
    }
}

val buildRustDebug by tasks.registering(Exec::class) {
    workingDir = rootProject.projectDir.parentFile
    environment("ANDROID_NDK_HOME", android.ndkDirectory.absolutePath)
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", "android/app/src/main/jniLibs",
        "build",
        "-p", "nocturne-app"
    )
}

val buildRustRelease by tasks.registering(Exec::class) {
    workingDir = rootProject.projectDir.parentFile
    environment("ANDROID_NDK_HOME", android.ndkDirectory.absolutePath)
    commandLine(
        "cargo", "ndk",
        "-t", "arm64-v8a",
        "-t", "x86_64",
        "-o", "android/app/src/main/jniLibs",
        "build",
        "--release",
        "-p", "nocturne-app"
    )
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
}
