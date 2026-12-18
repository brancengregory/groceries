package com.example.demokit.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import ui.App
import ui.configureGroceriesStorage

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        configureGroceriesStorage(filesDir.absolutePath)
        enableEdgeToEdge()
        setContent { App() }
    }
}
