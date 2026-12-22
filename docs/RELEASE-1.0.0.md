# OctoType 1.0.0

Выпуск включает оптимизации после аудита производительности и два пакета для Linux.

- **Free Practice** быстрее подбирает следующие 30 слов. Выбор слов, цифр и порядок заданий сохранены.
- **Audio** быстрее проверяет установленные голоса. Во время ожидания Python просыпается по завершении синтеза или по команде.
- **Интерфейс** повторно использует отрисованный текст при движении курсора. Анимации и эффекты сохранены.
- **История** очищается в фоне небольшими порциями. Срок хранения событий по умолчанию составляет 30 дней. История забегов и прогресс сохраняются.
- **Roadmap** показывает опубликованные статусы и доступен без интернета.

## Установка

Выберите [amd64 для Intel и AMD](https://github.com/Russian1am/OctoType/releases/download/v1.0.0/octotype_1.0.0_amd64.deb) или [arm64 для AArch64](https://github.com/Russian1am/OctoType/releases/download/v1.0.0/octotype_1.0.0_arm64.deb). В каталоге загрузки выполните

```bash
sudo apt install "./octotype_1.0.0_$(dpkg --print-architecture).deb"
```

В установленном пакете 0.9.9 можно воспользоваться **F2 → Check for updates**. Для более ранних версий доступна ручная установка. Схема базы данных осталась версии 4.

[Производительность](https://github.com/Russian1am/OctoType/blob/v1.0.0/docs/PERFORMANCE.md) · [Проверка подписей](https://github.com/Russian1am/OctoType/blob/v1.0.0/docs/UPDATES.md) · [Roadmap](https://github.com/Russian1am/OctoType/releases/download/v1.0.0/roadmap.html)
