package com.example.app

interface Named {
    fun label(): String
}

open class Base {
    fun validate(): Boolean = true
}
