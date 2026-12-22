# OctoType 1.0.1

Если новая версия найдена, но автоматическое обновление недоступно, кнопка **Update** показывает номер версии, причину и ссылку **Open release on GitHub**. Открытие результата через F2 не отправляет лишний запрос. Для повторной попытки есть **Retry**.

Приложение различает отказ в доступе и ограничение числа запросов. Подпись манифеста и SHA-256 пакета остаются обязательными для автоматической установки.

## Переход с 0.9.9 или 1.0.0

Если в старой версии появляется ошибка проверки, скачайте [amd64 для x86-64](https://github.com/Russian1am/OctoType/releases/download/v1.0.1/octotype_1.0.1_amd64.deb) или [arm64 для AArch64](https://github.com/Russian1am/OctoType/releases/download/v1.0.1/octotype_1.0.1_arm64.deb). [Проверьте подпись](https://github.com/Russian1am/OctoType/blob/v1.0.1/docs/UPDATES.md), закройте OctoType и в каталоге загрузки выполните

```bash
sudo apt install "./octotype_1.0.1_$(dpkg --print-architecture).deb"
```

Запустите `octotype` и проверьте номер версии по F2. Формат базы данных и настройки не изменились.
