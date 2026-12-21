# Окно
app-title = ShapeIt
start-heading = Начало
start-empty = Документов пока нет. Здесь появятся недавние файлы.
start-new-document = Новый документ
start-new-document-unavailable = Документы появятся вместе с ядром в следующей фазе работ.
settings-theme = Тема
theme-system = Системная
settings-language = Язык

# Командная строка
cli-about = ShapeIt — CAD для эскизов, тел, сборок и чертежей.
cli-mcp = Локальный MCP-сервер для ИИ-агентов.
cli-serve = Окно в браузере — для тестов и удалённого просмотра.
cli-run = Выполнить пакет команд.
cli-export = Экспортировать документ.
cli-not-yet = Команда «{ $command }» в этой версии пока недоступна.
cli-not-yet-next = Запустите «shapeit» без аргументов, чтобы открыть окно.
error-window = Не удалось открыть окно: { $reason }
error-window-next = Обновите драйвер видеокарты. Если не поможет, сообщите о проблеме с текстом выше.

# Команды
cmd-settings = Настройки…
cmd-quit = Выход
menu-file = Файл

# Настройки
settings-title = Настройки
settings-accent = Акцентный цвет
settings-accent-fixed = В темах высокого контраста свой акцент.
language-system = Как в системе
settings-saved-elsewhere = Настройки хранятся в { $path }
settings-set-aside = Файл настроек не удалось прочитать, поэтому используются значения по умолчанию. Старый файл сохранён как { $path }.
settings-save-failed = Не удалось сохранить настройки: { $reason }
settings-save-failed-next = Проверьте, что папка { $path } существует и в неё можно записывать.
notice-dismiss = Понятно

# Числа
number-empty = Введите число.
number-several-separators = В числе один десятичный разделитель: 2,5 или 2.5.
number-invalid = Это не число. Примеры: 12,5 · -3 · 1 500 · 2e3
number-out-of-range = Слишком большое число.

# Секреты
secret-unavailable = Системное хранилище ключей недоступно, поэтому ключ не сохранён.
secret-unavailable-next = В Linux установите и запустите службу Secret Service, например GNOME Keyring или KeePassXC, и повторите.

# Меню «Справка» и обновления
menu-help = Справка
cmd-check-updates = Проверить обновления
cmd-about = О программе ShapeIt
about-title = О программе ShapeIt
about-version = Версия { $version }
about-license = Распространяется по лицензии Apache 2.0.
about-privacy = Без учётной записи и телеметрии. Сеть используется только так, как описано в PRIVACY.md.
about-link-privacy = Приватность
about-link-license = Лицензия
about-link-notice = Сторонние компоненты
update-checking = Проверяю обновления…
update-none = У вас последняя версия.
update-available = Доступна версия ShapeIt { $version }.
update-portable = Скачайте её со страницы релизов: эта копия не обновляется сама.
update-now = Обновить
update-later = Позже
update-skip = Пропустить эту версию
update-open-page = Открыть страницу релизов
update-downloading = Скачиваю и проверяю обновление…
update-ready = Обновление установлено. ShapeIt запустится заново.
settings-check-updates = Проверять обновления при запуске
update-error-network = Не удалось связаться с сервером обновлений: { $reason }
update-error-network-next = Проверьте подключение к интернету и повторите через «Справка → Проверить обновления».
update-error-manifest = Не удалось прочитать описание последнего релиза.
update-error-manifest-next = Повторите позже; если не поможет, сообщите о проблеме.
update-error-signature = Скачанное обновление не подписано ShapeIt, поэтому оно не установлено.
update-error-signature-next = Ничего не изменилось. Скачайте новую версию со страницы релизов.
update-error-install = Не удалось установить обновление: { $reason }
update-error-install-next = Скачайте новую версию со страницы релизов и установите её вручную.

# Ассеты
assets-damaged = Часть встроенного содержимого ShapeIt отсутствует или повреждена.
assets-damaged-next = Переустановите ShapeIt или заново распакуйте portable-архив; ваши документы не затронуты.

# Акцент и редактор тем
accent-system = Системный
theme-edit = Изменить тему…
theme-import = Импорт темы…
theme-imported = Тема «{ $name }» импортирована.
theme-import-failed = Не удалось прочитать файл темы: { $reason }
theme-import-failed-next = Выберите файл .toml, экспортированный из ShapeIt.
theme-save-failed = Не удалось сохранить тему: { $reason }
theme-file-filter = Тема ShapeIt
theme-exported = Сохранено в { $path }
theme-export-failed = Не удалось сохранить тему: { $reason }
theme-editor-title = Редактор темы
theme-editor-new-name = Моя тема
theme-editor-name = Название
theme-editor-dark = Тёмная тема
theme-editor-save = Сохранить
theme-editor-cancel = Отмена
theme-editor-export = Экспорт…
theme-editor-delete = Удалить тему
theme-editor-contrast-ok = Весь текст и отметки читаются на всех фонах.
theme-editor-contrast-low = Некоторые цвета плохо читаются:
theme-editor-contrast-pair = { $fg } на фоне «{ $bg }»: { $ratio }:1, нужно { $min }:1
theme-editor-contrast-more = …и ещё { $count }
theme-editor-invalid = Один из цветов темы задан неверно.
theme-color-surface = Фон
theme-color-surface-sunken = Утопленный фон
theme-color-surface-raised = Приподнятый фон
theme-color-border = Рамки
theme-color-text = Текст
theme-color-text-muted = Второстепенный текст
theme-color-danger = Ошибки
theme-color-warning = Предупреждения
theme-color-success = Успех
theme-color-diff-added = Добавлено
theme-color-diff-removed = Удалено
theme-color-diff-changed = Изменено
theme-color-accent = Акцент
theme-color-on-accent = Текст на акценте

# Отрисовка
render-fell-back = Видеокарту использовать не удалось, поэтому ShapeIt рисует программно. Всё работает, но медленнее; обычно помогает обновление видеодрайвера.
settings-graphics = Графика
settings-software-render = Программная отрисовка
settings-software-render-hint = Рисовать без видеокарты. Медленнее; для компьютеров, где сбоит видеодрайвер. Действует после перезапуска.
cli-software-render = Рисовать без видеокарты, программным растеризатором системы

# Справка, отчёты и перенос настроек
cmd-help = Справка
cmd-report-problem = Сообщить о проблеме…
cmd-export-settings = Экспорт настроек…
cmd-import-settings = Импорт настроек…
help-title = Справка
help-search = Поиск
help-nothing-found = Ничего не найдено. Попробуйте другие слова.
report-title = Сообщить о проблеме
report-intro = Отсюда ничего не отправляется. Допишите, что вы делали и чего ожидали, затем скопируйте или сохраните текст и приложите его к задаче. Имена папок и пользователя, ключи и адреса почты удалены.
report-text = Отчёт
report-copy = Копировать
report-copied = Скопировано в буфер обмена.
report-save = Сохранить…
report-saved = Сохранено в { $path }
report-save-failed = Не удалось сохранить отчёт: { $reason }
report-open-issues = Открыть страницу задач
report-file-filter = Текст
crash-last-time = В прошлый раз ShapeIt неожиданно закрылся. Если захотите сообщить об этом, «Справка → Сообщить о проблеме» уже содержит сведения о сбое.
settings-file-filter = Настройки ShapeIt
settings-exported = Настройки сохранены в { $path }. Ключи в файл не входят: они остаются в системном хранилище.
settings-export-failed = Не удалось сохранить настройки: { $reason }
settings-imported = Настройки и темы импортированы.
settings-import-failed = Не удалось прочитать файл настроек: { $reason }
settings-import-failed-next = Выберите файл, сохранённый в ShapeIt командой «Экспорт настроек».
theme-editor-viewport = 3D-вид
theme-color-background-top = Фон сверху
theme-color-background-bottom = Фон снизу
theme-color-grid-minor = Сетка, мелкие линии
theme-color-grid-major = Сетка, основные линии
theme-color-axis-x = Ось X
theme-color-axis-y = Ось Y
theme-color-axis-z = Ось Z
theme-color-edges = Рёбра
theme-color-faces = Грани
menu-view = Вид
cmd-view-frame = Показать всё
cmd-view-front = Спереди
cmd-view-back = Сзади
cmd-view-right = Справа
cmd-view-left = Слева
cmd-view-top = Сверху
cmd-view-bottom = Снизу
cmd-view-isometric = Изометрия
cmd-view-projection = Перспектива или ортогональ
viewport-label = 3D-вид
viewcube-label = Куб ориентации
start-close = Закрыть
render-software-note = Работает программная отрисовка: так бывает в виртуальной машине и через удалённый рабочий стол. Всё работает, но большие модели поворачиваются медленнее.
render-software-help = Подробнее
render-software-hide = Скрыть
cli-mcp-failed = Соединение MCP прервалось: { $reason }
