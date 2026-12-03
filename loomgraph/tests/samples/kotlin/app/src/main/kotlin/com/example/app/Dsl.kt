package com.example.app

class Page {
    fun section(body: Section.() -> Unit) {}
    fun close() {}
}

class Section {
    fun line(text: String) {}
    fun close() {}
}

class Store(val page: Page) {
    fun close() {}
}

fun page(body: Page.() -> Unit): Page = Page()

fun Page.render(): String = ""

fun build(store: Store) {
    val made = page {
        section {
            line("a")
            close()
        }
    }
    made.render()
    store.close()
    store.page.close()
}
