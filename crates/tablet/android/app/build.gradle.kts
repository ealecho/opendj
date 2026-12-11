plugins {
    id("com.android.application")
}

android {
    namespace = "studio.openwave.opendj"
    compileSdk = 36

    defaultConfig {
        applicationId = "studio.openwave.opendj"
        // API 29 (Android 10) provides libamidi.so for midir's Android MIDI backend.
        minSdk = 29
        targetSdk = 35
        versionCode = 1
        versionName = "0.9.8-android"

        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
    }
}

val syncControllers by tasks.registering(Copy::class) {
    val listFile = file("../../controllers.txt")
    val resControllers = file("../../../../res/controllers")
    val outDir = file("src/main/assets/controllers")

    inputs.file(listFile)
    outputs.dir(outDir)

    val files = listFile.readLines()
        .map { it.trim() }
        .filter { it.isNotEmpty() && !it.startsWith("#") }

    from(resControllers) {
        for (f in files) {
            include(f)
        }
    }
    into(outDir)
}

tasks.named("preBuild") {
    dependsOn(syncControllers)
}
