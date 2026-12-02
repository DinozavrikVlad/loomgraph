package com.example.app

import android.os.Bundle
import com.example.app.util.Strings

const val TAG = "main"

class MainActivity : Base(), Named {
    override fun label(): String = Strings.clean(TAG)

    fun onCreate(state: Bundle?) {
        validate()
        this.start()
        Log.d(TAG, "x")
    }

    private fun start() {
        val h = Helper()
        h.run()
    }

    companion object {
        fun create(): MainActivity = MainActivity()
    }
}

object Helper {
    fun run() {}
}
