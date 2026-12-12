cmake_minimum_required(VERSION 3.22.1)
project("mpay_jni" C)
add_library(myanmar_pay_ffi SHARED IMPORTED)
set_target_properties(myanmar_pay_ffi PROPERTIES
    IMPORTED_LOCATION "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libmyanmar_pay_ffi.so"
)
add_library(mpay_jni SHARED mpay_jni.c)
target_link_libraries(mpay_jni myanmar_pay_ffi log)
