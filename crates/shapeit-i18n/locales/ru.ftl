# Окно
app-title = ShapeIt
start-heading = Начало
start-empty = Документов пока нет. Здесь появятся недавние файлы.
start-new-document = Новый документ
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
expression-unknown = Это имя не переменная и не функция.
expression-syntax = Выражение не дописано. Примеры: 40/2 · 2*(10+3,5) · sqrt(2)*10
expression-no-value = У выражения нет значения (деление на ноль?).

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
cmd-view-frame = Вписать в окно
cmd-view-front = Спереди
cmd-view-back = Сзади
cmd-view-right = Справа
cmd-view-left = Слева
cmd-view-top = Сверху
cmd-view-bottom = Снизу
cmd-view-isometric = Изометрия
cmd-view-projection = Перспектива или ортогональ
cmd-view-chat = Чат
viewport-label = 3D-вид
viewcube-label = Куб ориентации
start-close = Закрыть
render-software-note = Работает программная отрисовка: так бывает в виртуальной машине и через удалённый рабочий стол. Всё работает, но большие модели поворачиваются медленнее.
render-software-help = Подробнее
render-software-hide = Скрыть
cli-mcp-failed = Соединение MCP прервалось: { $reason }

# Документ
menu-edit = Правка
menu-model = Модель
cmd-new = Новый документ
cmd-open = Открыть…
cmd-save = Сохранить
cmd-save-as = Сохранить как…
cmd-undo = Отменить
cmd-redo = Повторить
cmd-delete = Удалить
cmd-cancel = Прервать операцию
cmd-add-box = Параллелепипед
cmd-add-cylinder = Цилиндр
cmd-add-sphere = Сфера
cmd-add-cone = Конус
cmd-add-torus = Тор
cmd-union = Объединить
cmd-subtract = Вычесть
cmd-intersect = Пересечь
bodies-heading = Тела
bodies-empty = Тел пока нет. Добавьте их из меню «Модель».
body-show = Показать
body-hide = Скрыть
body-name = Имя
body-rename = Переименовать
body-edit = Изменить параметры
prop-size = Размер
prop-radius = Радиус
prop-height = Высота
prop-major = Радиус кольца
prop-minor = Радиус трубки
prop-position = Положение
boolean-needs-two = Выберите два тела или больше: первое — что изменить, остальные — инструменты. Shift или Ctrl добавляют тело к выбору.
status-rebuilding = Пересчёт модели…
status-cancel = Прервать
status-cancelled = Пересчёт прерван, модель отстаёт от истории.
status-rebuild = Пересчитать
status-step-failed = Шаг { $step } не выполнен
status-volume = Объём { $volume } мм³ · площадь { $area } мм²
unsaved-title = Сохранить изменения?
unsaved-text = Если не сохранить, изменения пропадут.
unsaved-save = Сохранить
unsaved-discard = Не сохранять
unsaved-cancel = Отмена
file-default-name = Деталь
file-read-only = Файл открыт только для чтения: его редактирует другая копия ShapeIt. Сохраните его под другим именем, чтобы изменить.
file-opened-read-only = Этот файл уже открыт в другой копии ShapeIt, поэтому здесь он открыт только для чтения.
file-error-io = Не удалось прочитать или записать файл.
file-error-not-shapeit = Это не файл ShapeIt.
file-error-corrupt = Файл ShapeIt повреждён. Если рядом есть копия с расширением .bak, откройте её.
file-error-newer = Файл сохранён в более новой версии ShapeIt (схема { $schema }). Обновите программу, чтобы его открыть.
file-error-locked = Файл редактирует другая копия ShapeIt.
core-error-invalid-input = Такие размеры не дают тела.
core-hint-invalid-input = Проверьте, что размеры больше нуля, а у тора радиус трубки меньше радиуса кольца.
core-error-unsupported = Ядро не смогло выполнить эту операцию для этой геометрии.
core-hint-unsupported = Сдвиньте тела, чтобы их грани не совпадали точно, или разбейте операцию на несколько.
core-error-invalid-result = Получилось незамкнутое тело, поэтому результат отброшен.
core-hint-invalid-result = Измените размеры или положение тел и повторите.
core-error-crashed = Ядро аварийно остановилось на этом шаге. Документ не пострадал.
core-hint-crashed = Измените параметры шага. Если повторяется, сообщите о проблеме из меню «Справка».
core-error-timed-out = Шаг считался дольше допустимого и был остановлен.
core-hint-timed-out = Упростите операцию или увеличьте лимит времени в настройках.
core-error-cancelled = Шаг прерван.
core-hint-cancelled = Нажмите «Пересчитать», чтобы продолжить.
body-faceted = Тело-сетка: точные поверхности не сохранились.
body-faceted-why = Ядро не смогло выполнить булеву операцию точно, поэтому она выполнена на мелкой сетке (отклонение не больше 0,0002 размера). Объём и форма верны, но в STEP тело уйдёт гранями-треугольниками.
start-recent = Недавние
start-recent-missing = Файла больше нет на этом месте.
start-examples = Примеры
start-examples-missing = Примеры не найдены: папка assets повреждена или отсутствует. Переустановите или восстановите программу.
cli-mcp-file = Файл .shapeit, с которым работать; если его нет, он будет создан. Без него — открытое окно ShapeIt, если оно есть.
cli-serve-file = Файл .shapeit, который открыть.
cli-serve-port = Порт на 127.0.0.1; 0 — выбрать свободный.
cli-serve-ready = ShapeIt доступен по адресу { $url }
cli-serve-ready-next = Откройте его в браузере на этом компьютере; чтобы смотреть с другого, пробросьте порт через SSH. Ctrl+C останавливает.
cli-serve-failed = ShapeIt не удалось запустить в браузере: { $reason }
file-newer-opened = Файл сохранён в ShapeIt { $version }. Обновите программу, чтобы его редактировать; пока он открыт только для просмотра, и то, чего эта версия не знает, не показано.
file-newer-schema = схема
file-newer-check = Проверить обновления
file-newer-read-only = Файл сохранён в более новой версии ShapeIt и открыт только для просмотра. Сохраните копию под другим именем или обновите программу.
cli-info = Показать тела и шаги файла .shapeit; файл не меняется.
cli-regen = Перестроить файл .shapeit и сообщить, какие шаги не построились (код выхода 1).
cli-arg-file = Файл .shapeit.
cli-arg-json = Вывести JSON вместо текста.
cli-arg-out = Куда записать; формат по расширению (пока только .stl).
cli-arg-tolerance = Допуск сетки, мм.
cli-file-error = Не удалось прочитать: { $reason }
cli-info-head = { $file }: шагов — { $steps }, тел — { $bodies }; единицы — мм.
cli-info-newer = Файл сохранён в { $version }: показано то, что понимает эта версия.
cli-info-body = { $id } «{ $name }»: объём { $volume } мм³, граней { $faces }
cli-info-failed = { $step } не построился. { $message } { $hint } ({ $reason })
cli-regen-ok = Все шаги построились.
cli-export-formats = Пока экспорт только в STL: дайте файлу расширение .stl. Остальные форматы появятся позже.
cli-export-tolerance = Допуск должен быть числом не меньше 0,001 мм.
cli-export-done = Записано { $file }: треугольников — { $triangles }.
core-error-missing-body = Шаг ссылается на тело, которого в этот момент уже нет или ещё нет.
core-hint-missing-body = Отмените удаление или объединение, которое забрало это тело, или выберите другое тело.

## Выбор во вьюпорте
pick-filter = Выбор
pick-filter-auto = Авто
pick-filter-bodies = Тела
pick-filter-faces = Грани
pick-filter-edges = Рёбра
pick-filter-vertices = Вершины
menu-hide-selected = Скрыть выбранное
menu-show-all = Показать скрытые тела
menu-clear-selection = Снять выбор
status-edge = { $body }, ребро e{ $edge }: { $length } мм
status-vertex = { $body }, вершина v{ $vertex }: { $x }; { $y }; { $z } мм
status-face = { $body }, грань f{ $face }
status-parts = Выбрано: { $count }

## Предложения
proposal-from-chat = Предложение из чата
proposal-from-client = Предложение от { $client }
proposal-changes = Изменения: { $list }
proposal-building = Предложение пересчитывается…
proposal-volume = Объём { $before } → { $after } мм³ ({ $delta })
proposal-size = Габарит { $before } → { $after } мм
proposal-legend-added = Добавлено
proposal-legend-changed = Изменено
proposal-legend-removed = Удалено
proposal-accept = Принять
proposal-reject = Отклонить
proposal-replay = Проиграть заново
proposal-stale = Документ изменился после того, как предложение было сделано.
proposal-replay-failed = Изменение { $number } предложения не проигрывается заново: { $reason }
proposal-undo-label = Принять предложение

## MCP-клиенты окна
settings-mcp = MCP-клиенты
settings-accept-external = Разрешить клиентам принимать свои предложения
settings-accept-external-hint = Выключено: изменения Claude Desktop, Cursor и других клиентов ждут в предложении, пока вы не примете или не отклоните их.
mcp-bridge-failed = MCP-клиенты не могут подключиться к этому окну: { $reason }

## Чат
chat-title = Чат
chat-new = Новый чат
chat-empty-title = Модель для чата не настроена
chat-empty-setup = Укажите адрес OpenAI-совместимого API, имя модели и ключ в Настройки → Чат. Подойдёт и локальный сервер вроде Ollama или LM Studio.
chat-empty-mcp = Агенты вроде Claude Desktop или Cursor работают с этим окном и без чата: добавьте `shapeit mcp` в их MCP-серверы.
chat-open-settings = Открыть настройки
chat-hint = Спросите о модели или о том, что изменить. Изменения придут предложением, которое вы примете или отклоните.
chat-thinking = Думаю…
chat-local-note = Локальная модель на этом компьютере. Она справляется с простыми правками; для сложных подключите более сильную модель в настройках.
chat-proposal = Чат предлагает изменения:
chat-pin = Прикрепить выбор
chat-pin-hint = Следующее сообщение сообщит модели, что выбрано.
chat-unpin = Открепить
chat-input-label = Сообщение
chat-input-hint = Сообщение (Enter — отправить, Shift+Enter — новая строка)
chat-send = Отправить
chat-stop = Остановить
chat-you = Вы
chat-assistant = ShapeIt
chat-error-not-set = Модель для чата не задана: укажите её адрес в настройках.
chat-error-network = Модель для чата недоступна: { $reason }
chat-error-refused = Модель для чата отказала ({ $status }): { $reason }
chat-error-bad-reply = Модель для чата прислала ответ, который ShapeIt не может прочитать: { $reason }
chat-error-cancelled = Остановлено.
chat-error-too-many-calls = Остановлено после { $count } вызовов инструментов за один ответ; попросите шаг поменьше.
chat-error-local = Локальная модель не запустилась: { $reason }
settings-chat-address = Адрес модели для чата
settings-chat-address-hint = Базовый адрес OpenAI-совместимого API. Запросы уходят туда только когда вы отправляете сообщение.
settings-chat-model = Модель для чата
settings-chat-key = Ключ модели
settings-chat-key-hint = Ключ
settings-chat-key-save = Сохранить ключ
settings-chat-key-remove = Удалить ключ
settings-chat-key-saved = Ключ хранится в системном хранилище ключей.
settings-chat-key-none = Ключ не сохранён.

## Диалог файлов serve
path-dialog-up = Вверх
path-dialog-name = Имя файла
path-dialog-open = Открыть
path-dialog-save = Сохранить
path-dialog-cancel = Отмена

## Эскиз
sketch-status-defined = Полностью определён
sketch-status-under = Определён не полностью
sketch-status-conflict = Ограничения противоречат друг другу
snap-point = Точка
snap-midpoint = Середина
snap-center = Центр
snap-crossing = Пересечение
snap-on = На кривой
snap-grid = Сетка
cmd-sketch = Эскиз
sketch-tool-select = Выбор
sketch-tool-line = Линия
sketch-tool-rectangle = Прямоугольник
sketch-tool-circle = Окружность
sketch-tool-arc = Дуга
sketch-tool-polygon = Многоугольник
sketch-tool-point = Точка
sketch-tool-dimension = Размер
sketch-tool-trim = Обрезать
sketch-tool-construction = Вспомогательная
sketch-done = Готово
sketch-dimension-value = Значение
sketch-freedom = { $count ->
    [one] осталась { $count } степень свободы
    [few] осталось { $count } степени свободы
   *[other] осталось { $count } степеней свободы
}
sketch-typing-hint = Введите длину или x;y и нажмите Enter. Esc — шаг назад.
sketches-heading = Эскизы
sketch-name = Эскиз { $number }
