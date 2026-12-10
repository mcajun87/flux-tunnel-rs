MY_PATH := $(call my-dir)
HEV_ROOT := $(abspath $(MY_PATH)/../../hev)

# hev-socks5-tunnel 自身模块（libhev-socks5-tunnel.so）
include $(HEV_ROOT)/Android.mk

# FluxTunnel 的 JNI 桥
include $(CLEAR_VARS)
LOCAL_PATH := $(MY_PATH)
LOCAL_MODULE := flux_tun
LOCAL_SRC_FILES := $(MY_PATH)/flux_tun_jni.c
LOCAL_C_INCLUDES := $(HEV_ROOT)/src $(HEV_ROOT)/src/misc
LOCAL_SHARED_LIBRARIES := hev-socks5-tunnel
LOCAL_LDLIBS := -llog
LOCAL_CFLAGS := -O2 -std=c11 -Wno-unused-parameter
LOCAL_LDFLAGS := -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384
include $(BUILD_SHARED_LIBRARY)
