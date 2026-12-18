plugins {
    alias(libs.plugins.kotlin.multiplatform)
    alias(libs.plugins.android.kotlin.multiplatform.library)
    alias(libs.plugins.compose.multiplatform)
    alias(libs.plugins.compose.compiler)
}

val isMacOs = System.getProperty("os.name").startsWith("Mac")

kotlin {
    jvmToolchain(21)

    android {
        namespace = "com.example.demokit.shared"
        compileSdk {
            version =
                release(
                    libs.versions.android.compile.sdk.major
                        .get()
                        .toInt(),
                ) {
                    minorApiLevel =
                        libs.versions.android.compile.sdk.minor
                            .get()
                            .toInt()
                }
        }
        minSdk =
            libs.versions.android.min.sdk
                .get()
                .toInt()
        androidResources.enable = true
    }

    if (isMacOs) {
        listOf(iosArm64(), iosSimulatorArm64()).forEach { target ->
            target.binaries.framework {
                baseName = "Shared"
                isStatic = true
            }
        }
    }

    sourceSets {
        commonMain.dependencies {
            // Generated UniFFI Kotlin bindings (com.example.demokit.*).
            implementation(project(":bindings"))
            implementation(libs.compose.animation)
            implementation(libs.compose.runtime)
            implementation(libs.compose.foundation)
            implementation(libs.compose.ui)
            implementation(libs.kotlinx.coroutines.core)
        }
    }
}
