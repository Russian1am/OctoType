# OctoType 0.9.9

[Скачать пакет для Ubuntu и Debian · x86-64](https://github.com/Russian1am/OctoType/releases/download/v0.9.9/octotype_0.9.9_amd64.deb) · [SHA-256](https://github.com/Russian1am/OctoType/releases/download/v0.9.9/octotype_0.9.9_amd64.deb.sha256) · [Как проверить подпись](https://github.com/Russian1am/OctoType/blob/v0.9.9/docs/UPDATES.md)

**Переход с 0.9.8** выполняется вручную. Закройте приложение, скачайте пакет и выполните в каталоге загрузки

```bash
sudo apt install ./octotype_0.9.9_amd64.deb
```

Запустите `octotype`. Если раньше вы использовали `./install.sh`, локальный ярлык может по-прежнему запускать старую копию. Версия видна в настройках по F2.

## Обновления

- При запуске OctoType проверяет стабильные выпуски на GitHub в фоне. Тренировки работают и без сети. Проверить вручную можно через **F2 → Check for updates**.
- При обнаружении подходящего подписанного пакета вверху справа появится **Update**. Посмотрите список изменений и выберите **Later** или **Download & Install**. Загрузку можно отменить.
- Приложение проверяет подпись Sigstore, версию, архитектуру, размер и SHA-256. Установку выполняет PackageKit с системным подтверждением. Перезапуск можно отложить.
- Перед установкой и миграцией базы данных создаётся проверенная резервная копия. Схема SQLite осталась версии 4.

Сборки из исходников обновляются прежним способом. [План развития](https://github.com/Russian1am/OctoType/blob/main/docs/ROADMAP.md) · [Интерактивная версия](https://github.com/Russian1am/OctoType/releases/download/v0.9.9/roadmap.html)
