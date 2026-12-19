package com.blokirovka.core.ui

import com.blokirovka.core.model.AppLanguage
import java.util.Locale

/**
 * Простая локализация RU / EN / Системный.
 */
object Str {
    fun isEnglish(lang: AppLanguage): Boolean = when (lang) {
        AppLanguage.EN -> true
        AppLanguage.RU -> false
        AppLanguage.SYSTEM -> Locale.getDefault().language.lowercase() != "ru"
    }

    fun pick(lang: AppLanguage, ru: String, en: String): String =
        if (isEnglish(lang)) en else ru
}
