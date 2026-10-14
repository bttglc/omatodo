package io.github.bttglc.omatodo

/** Steps run by a script (`tools/e2e/phone_sync.py`, the monkey check), never by the normal suite. */
@Retention(AnnotationRetention.RUNTIME)
@Target(AnnotationTarget.CLASS, AnnotationTarget.FUNCTION)
annotation class ScriptOnly
