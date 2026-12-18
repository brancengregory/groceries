plugins {
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.android.kotlin.multiplatform.library)
    alias(libs.plugins.oxikt)
}

// Keep these in sync with gradle/libs.versions.toml. Reading libs.versions.*
// from this script's body trips Gradle 9.8.2's Kotlin DSL accessor generation
// when the OxiKT plugin is applied ("Illegal class name ... Build_gradle").
val uniffiPackageName = "com.example.demokit"
val compileSdkMajor = 37
val compileSdkMinor = 1
val minSdkVersion = 29
val androidNdkVersion = "28.2.13676358"

val isMacOs = System.getProperty("os.name").startsWith("Mac")

// OxiKT builds `ffi/` for each Kotlin target, generates the UniFFI Kotlin
// Multiplatform bindings, and wires the native libraries / cinterop.
uniffi {
    generateFromLibrary {
        packageName = uniffiPackageName
    }
}

cargo {
    packageDirectory = rootProject.layout.projectDirectory.dir("../ffi")
    targetDirectory = rootProject.layout.projectDirectory.dir("../build/cargo-target")
    this.ndkVersion = androidNdkVersion
}

kotlin {
    jvmToolchain(21)

    android {
        namespace = "com.example.demokit.bindings"
        compileSdk {
            version = release(compileSdkMajor) {
                minorApiLevel = compileSdkMinor
            }
        }
        minSdk = minSdkVersion
        withHostTest {}
    }

    if (isMacOs) {
        iosArm64()
        iosSimulatorArm64()
    }

    sourceSets {
        commonTest.dependencies {
            implementation(libs.kotlin.test)
        }
        getByName("androidHostTest").dependencies {
            implementation(libs.kotlin.test)
        }
    }
}
