# Сборка под Linux

На Ubuntu и Debian запустите `./install-deps.sh` из распакованного проекта, затем `./run.sh --build`. Для установки пакетов скрипт вызывает sudo и apt-get. Он устанавливает rustup с sh.rustup.rs при отсутствии rustup и подготавливает словари через setup.sh. Команда `./install-deps.sh --dry-run` покажет план без установки. Вариант `./install-deps.sh --tests` дополнительно установит инструменты для тестов X11. Модели Audio и их библиотеки загружаются из меню Audio.

## Ручная установка

Установите актуальный стабильный Rust через [rustup](https://rustup.rs). Для проекта нужен стандарт Rust 2024 и инструменты rustfmt, clippy. Файл rust-toolchain.toml выбирает stable. Системные пакеты устанавливаются отдельно. Примеры команд для администратора

```bash
# Debian или Ubuntu
apt install build-essential libgtk-4-dev libsqlite3-dev libcurl4-openssl-dev cmake pkg-config
# Fedora
dnf install gcc gtk4-devel sqlite-devel libcurl-devel cmake pkgconf-pkg-config
# Arch
pacman -S base-devel gtk4 sqlite curl cmake pkgconf
```

Понадобятся шрифт с кириллицей, GTK4 и SQLite с поддержкой WAL, UPSERT, VACUUM INTO и unixepoch() (SQLite ≥3.38). Используйте современный дистрибутив с GTK ≥4.0. Сначала вызовите ./setup.sh, затем ./build.sh и ./run.sh. Для первой сборки нужен доступ к crates.io или заполненный кэш Cargo. Для автономной установки заранее выполните cargo fetch --locked с установленным toolchain.

| Команда | Результат |
|---|---|
| ./setup.sh --offline | Проверки и компиляция словарей из локальных данных |
| ./build.sh --offline | Переносимая release-сборка без загрузки crates |
| ./build.sh --native | LLVM target-cpu=native для данной машины |
| ./run.sh --build | Принудительное обращение к Cargo и запуск |
| ./target/release/octotype | Прямой запуск с обычным выбором рендерера GTK |
| ./profile.sh run | Профиль profiling с символами |
| ./profile.sh memory --benchmark | Разовый анализ heaptrack в изолированной базе |
| ./profile.sh cpu --benchmark | perf record с DWARF при разрешённых системных счётчиках |
| ./profile.sh flame --benchmark | cargo-flamegraph и perf |

Профилирование по умолчанию запускает бинарник напрямую. Для сравнения с run.sh экспортируйте GSK_RENDERER=cairo и GDK_DISABLE=gl,vulkan. Не переносите бинарник native на процессор с другим набором инструкций. Переменная CARGO_TARGET_DIR поддерживается всеми скриптами. Если pkg-config не видит gtk4 или sqlite3, проверьте -dev пакеты и PKG_CONFIG_PATH. При ограниченной RAM используйте CARGO_BUILD_JOBS=1.

## Установка в меню Ubuntu

Выполните `./install.sh` из рабочей копии. Скрипту нужен Python 3 для экранирования пути в desktop-файле. Он устанавливает программу и словари в `$XDG_DATA_HOME/octotype/app`, SVG в `icons/hicolor/scalable/apps` и ярлык io.github.Russian1am.OctoType.desktop в `applications` относительно того же каталога данных. По умолчанию используется `~/.local/share`. Права администратора для установки приложения не нужны. Повторный запуск обновляет программу. Пользовательские файлы в `octotype/corpus` имеют приоритет.

## Сборка пакета Debian

В Ubuntu или Debian установите зависимости сборки, включая `dpkg-dev` и `binutils`. Запустите `./package-deb.sh` от обычного пользователя. Скрипт пересобирает оба словаря, проверяет отсутствие RPATH и RUNPATH, получает зависимости через `dpkg-shlibdeps` и создаёт пакет для архитектуры системы. Готовый файл и его SHA-256 находятся в `target/debian/` или `$CARGO_TARGET_DIR/debian/`.

Для официальных пакетов используется [сборка с подписью](UPDATES.md#выпуск). Пакет устанавливает зависимости от системных сертификатов и packagekit-tools. Для сборки приложения из исходников необходимы также заголовочные файлы libcurl, CMake и компилятор C для криптографической библиотеки.
