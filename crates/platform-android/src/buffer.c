#include <jni.h>
#include <sys/eventfd.h>

// One coalescing counter per surface. The Java looper watches a duplicate.
int sn_event_fd(void) {
    return eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
}

// Never retain a Java reference or buffer address beyond the current call.
void *sn_buffer(JNIEnv *env, jobject buffer, jlong required) {
    if (!buffer || (*env)->GetDirectBufferCapacity(env, buffer) < required) return NULL;
    return (*env)->GetDirectBufferAddress(env, buffer);
}

jstring sn_string(JNIEnv *env, const jchar *text, jint length) {
    return (*env)->NewString(env, text, length);
}
