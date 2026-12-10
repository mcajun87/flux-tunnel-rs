/*
 * FluxTunnel tun2socks 桥接层：把 VpnService 拿到的 tun fd 交给 hev-socks5-tunnel，
 * 让系统流量经 SOCKS5（mihomo mixed 端口）出网。
 */

#include <jni.h>
#include <android/log.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

#include "hev-main.h"

#define TAG "FluxTun"
#define LOGI(...) __android_log_print(ANDROID_LOG_INFO, TAG, __VA_ARGS__)

static int g_running = 0;
static int g_joinable = 0;
static pthread_t g_thread;
static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;

typedef struct
{
    unsigned char *cfg;
    unsigned int len;
    int fd;
} TunData;

static void *
tun_thread (void *arg)
{
    TunData *d = (TunData *)arg;
    LOGI ("hev start fd=%d cfg=%u bytes", d->fd, d->len);
    int r = hev_socks5_tunnel_main_from_str (d->cfg, d->len, d->fd);
    LOGI ("hev exit %d", r);
    free (d->cfg);
    free (d);
    __atomic_store_n (&g_running, 0, __ATOMIC_RELEASE);
    return NULL;
}

JNIEXPORT jboolean JNICALL
Java_com_mcajun87_fluxtunnel_compose_Tunnel_nativeStart (JNIEnv *env,
                                                         jobject thiz,
                                                         jstring cfg, jint fd)
{
    (void)thiz;
    jboolean ok = JNI_FALSE;
    const char *s = NULL;
    TunData *d = NULL;

    pthread_mutex_lock (&g_lock);
    if (__atomic_load_n (&g_running, __ATOMIC_ACQUIRE))
        goto done;
    if (g_joinable) {
        pthread_join (g_thread, NULL);
        g_joinable = 0;
    }

    s = (*env)->GetStringUTFChars (env, cfg, NULL);
    if (!s)
        goto done;

    d = (TunData *)calloc (1, sizeof (TunData));
    if (!d)
        goto done;

    d->len = (unsigned int)strlen (s);
    d->cfg = (unsigned char *)malloc (d->len + 1);
    if (!d->cfg) {
        free (d);
        d = NULL;
        goto done;
    }
    memcpy (d->cfg, s, d->len + 1);
    d->fd = fd;

    __atomic_store_n (&g_running, 1, __ATOMIC_RELEASE);
    if (pthread_create (&g_thread, NULL, tun_thread, d) != 0) {
        __atomic_store_n (&g_running, 0, __ATOMIC_RELEASE);
        free (d->cfg);
        free (d);
        goto done;
    }
    g_joinable = 1;
    ok = JNI_TRUE;

done:
    if (s)
        (*env)->ReleaseStringUTFChars (env, cfg, s);
    pthread_mutex_unlock (&g_lock);
    return ok;
}

JNIEXPORT jboolean JNICALL
Java_com_mcajun87_fluxtunnel_compose_Tunnel_nativeStop (JNIEnv *env, jobject thiz)
{
    (void)env;
    (void)thiz;
    pthread_mutex_lock (&g_lock);
    if (g_joinable) {
        if (__atomic_load_n (&g_running, __ATOMIC_ACQUIRE))
            hev_socks5_tunnel_quit ();
        pthread_join (g_thread, NULL);
        g_joinable = 0;
    }
    __atomic_store_n (&g_running, 0, __ATOMIC_RELEASE);
    pthread_mutex_unlock (&g_lock);
    return JNI_TRUE;
}

JNIEXPORT jboolean JNICALL
Java_com_mcajun87_fluxtunnel_compose_Tunnel_nativeRunning (JNIEnv *env,
                                                           jobject thiz)
{
    (void)env;
    (void)thiz;
    return __atomic_load_n (&g_running, __ATOMIC_ACQUIRE) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jlongArray JNICALL
Java_com_mcajun87_fluxtunnel_compose_Tunnel_nativeStats (JNIEnv *env,
                                                         jobject thiz)
{
    (void)thiz;
    size_t tx_packets = 0, rx_packets = 0, tx_bytes = 0, rx_bytes = 0;
    jlong array[4];
    jlongArray res;

    hev_socks5_tunnel_stats (&tx_packets, &tx_bytes, &rx_packets, &rx_bytes);
    array[0] = (jlong)tx_packets;
    array[1] = (jlong)tx_bytes;
    array[2] = (jlong)rx_packets;
    array[3] = (jlong)rx_bytes;

    res = (*env)->NewLongArray (env, 4);
    if (!res)
        return NULL;
    (*env)->SetLongArrayRegion (env, res, 0, 4, array);
    return res;
}
