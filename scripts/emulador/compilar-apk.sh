#!/bin/bash
# Copia el código Android del proyecto al disco WD Red y compila la APK de depuración (log en build.log).
A="${ML_ANDROID_DIR:-/mnt/wd-red-1tb/MobileLogin-Android}"
AQUI="$(cd "$(dirname "$0")" && pwd)"
export JAVA_HOME=$A/jdk ANDROID_HOME=$A/sdk ANDROID_SDK_ROOT=$A/sdk GRADLE_USER_HOME=$A/gradle-home
rsync -a --delete --exclude build --exclude .gradle "$AQUI/../../android/" $A/src/
cd $A/src && ./gradlew --no-daemon -q assembleDebug > $A/build.log 2>&1; echo "salida=$?" >> $A/build.log
grep -E '^e: |salida=|BUILD|warning:.*unused' $A/build.log | head -30
