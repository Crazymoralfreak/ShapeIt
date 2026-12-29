# Проход программы по сценариям

Этап 4 плана переработки: каждая команда и то, чем она проверена. Оконный тест запускает настоящее окно программы и подаёт ему события указателя и клавиатуры.

## Что проверено мышью в нативном окне

В фоновом режиме управления компьютером нажимаются кнопки и пункты, а щелчки по координатам 3D-вида до холста не доходят. Поэтому в нативном окне проверены запуск, стартовый экран, создание эскиза и выбор инструментов; рисование и выбор на холсте — оконными тестами.

## Найденные дефекты

| Что было | Что стало | Тест |
|---|---|---|
| Скругление шире грани проходило молча и срезало половину куба | Отклоняется с наибольшим допустимым радиусом | `wider_than_the_face_is_refused`, `what_broke_in_the_trial_stays_fixed` |
| Перенос и удаление отверстия в сеточном теле оставляли дырявую сетку | Отверстие закрывается без булевой операции; после булевой убираются плёнки нулевой толщины | `what_broke_in_the_trial_stays_fixed` |
| Ошибки шагов нигде не сохранялись | Журнал диагностики, его конец входит в отчёт о проблеме | `a_step_that_fails_is_written_to_the_diagnostic_log_once` |
| Подсказка шага пряталась под карточкой состояния эскиза; пустой эскиз назывался «Полностью определён» | Подсказка выше карточки; пустой эскиз без карточки | `an_empty_sketch_says_nothing_about_being_defined` |

## Команды

Всего 111; без оконного теста 11.

| Команда | Имя | Чем проверена |
|---|---|---|
| Новый документ | `file.new` | `closing_with_unsaved_changes_asks_first` |
| Открыть | `file.open` | `without_a_model_the_chat_explains_how_to_set_it_up`, `unsaved_work_is_autosaved_and_offered_after_a_crash` |
| Сохранить | `file.save` | `a_new_theme_is_made_in_the_editor_and_saved`, `closing_with_unsaved_changes_asks_first` |
| Сохранить как | `file.save-as` | `serve_shows_the_window_in_a_browser_and_takes_its_input`, `a_saved_script_is_found_by_name_and_runs_on_the_document` |
| Сохранить как заготовку | `file.save-blank` | `a_document_saved_as_a_blank_goes_in_from_my_blanks_and_its_card_sets_a_parameter` |
| Версии | `file.versions` | `a_version_is_saved_and_gone_back_to_from_the_file_menu` |
| Импортировать | `file.import` | открывает системный диалог, в тестах не запускается |
| Экспорт | `file.export` | открывает системный диалог, в тестах не запускается |
| Быстрый экспорт | `file.quick-export` | открывает системный диалог, в тестах не запускается |
| Сравнить с файлом | `file.compare` | открывает системный диалог, в тестах не запускается |
| Эскиз из картинки | `sketch.from-picture` | открывает системный диалог, в тестах не запускается |
| Корпус под плату | `model.enclosure` | открывает системный диалог, в тестах не запускается |
| Вписать в скан | `model.fit-scan` | `the_remaining_commands_do_what_they_say` |
| Лист из эскиза | `sheet.base` | `a_sheet_is_made_from_a_sketch_and_its_flat_pattern_is_shown` |
| Фланец | `sheet.flange` | `a_sheet_is_made_from_a_sketch_and_its_flat_pattern_is_shown` |
| Подгибка кромки | `sheet.hem` | `the_remaining_commands_do_what_they_say` |
| Сгиб по линии | `sheet.fold` | `the_remaining_commands_do_what_they_say` |
| Вырез в листе | `sheet.cut` | `the_remaining_commands_do_what_they_say` |
| Развёртка | `sheet.flat` | `a_sheet_is_made_from_a_sketch_and_its_flat_pattern_is_shown` |
| Раскрой листа | `sheet.nesting` | `a_sheet_is_made_from_a_sketch_and_its_flat_pattern_is_shown` |
| Положение на столе | `make.orientation` | `orientation_and_estimate_cards_answer` |
| Масса, цена и время печати | `make.estimate` | `orientation_and_estimate_cards_answer`, `the_print_button_of_the_toolbar_opens_its_menu` |
| Решётка внутри | `make.lattice` | `a_lattice_is_built_from_its_card` |
| Рельеф по картинке | `make.relief` | `a_relief_is_raised_on_the_picked_face` |
| Форма для литья | `make.mold` | `a_mould_of_two_halves_is_made_and_the_part_hidden` |
| Подготовить 3MF для слайсера | `make.slicer-export` | `a_3mf_for_a_slicer_carries_extruders_and_modifiers` |
| Отправить на принтер | `make.send` | `a_printer_is_added_and_asked_for_its_status` |
| Материал | `body.material` | `a_material_is_given_from_its_card` |
| Реалистичный вид | `view.realistic` | `the_lighting_card_sets_the_scene` |
| Освещение сцены | `view.environment` | `the_lighting_card_sets_the_scene` |
| Сохранить снимок | `file.save-image` | `the_cards_of_showing_open_and_write_their_files` |
| Записать анимацию | `file.record` | `the_cards_of_showing_open_and_write_their_files` |
| Экспорт в HTML-просмотрщик | `file.export-viewer` | `the_cards_of_showing_open_and_write_their_files` |
| Экспорт для AR | `file.export-ar` | открывает системный диалог, в тестах не запускается |
| Чертёж | `drawing.sheet` | `the_drawing_window_shows_fixes_exports_and_keeps_the_sheet` |
| Деталь по чертежу | `drawing.from` | открывает системный диалог, в тестах не запускается |
| Сборка | `assembly.open` | `the_assembly_card_offers_a_screw_for_a_picked_hole` |
| Проверить пересечения | `assembly.clashes` | `parts_that_overlap_are_found_and_shown` |
| Здание | `building.open` | `a_house_is_built_from_the_card` |
| Обработка на станке | `cam.open` | `a_part_is_machined_from_the_card` |
| Сглаженные формы | `subd.open` | `a_smooth_body_is_shaped_from_the_card` |
| Прочность и оптимизация | `fea.open` | `a_bar_is_checked_and_lightened_from_the_card` |
| Отменить | `edit.undo` | `a_sketch_is_drawn_sized_and_left`, `a_sketch_is_extruded_from_the_window_as_one_step` |
| Повторить | `edit.redo` | `bodies_are_made_combined_undone_and_saved` |
| Удалить | `edit.delete` | `a_construction_plane_from_the_menu_takes_a_sketch_and_can_be_deleted`, `a_version_is_saved_and_gone_back_to_from_the_file_menu` |
| Переименовать | `edit.rename` | `the_remaining_commands_do_what_they_say` |
| Копировать объекты | `edit.copy` | `the_remaining_commands_do_what_they_say` |
| Вставить объекты | `edit.paste` | `the_remaining_commands_do_what_they_say` |
| Следующая грань | `select.next-face` | `the_remaining_commands_do_what_they_say` |
| Предыдущая грань | `select.previous-face` | `the_remaining_commands_do_what_they_say` |
| Прервать операцию | `edit.cancel` | `a_sketch_is_extruded_from_the_window_as_one_step`, `the_remaining_commands_do_what_they_say` |
| Параллелепипед | `model.box` | `bodies_are_made_combined_undone_and_saved`, `closing_with_unsaved_changes_asks_first` |
| Цилиндр | `model.cylinder` | `bodies_are_made_combined_undone_and_saved`, `a_proposal_is_shown_compared_and_accepted_as_one_step` |
| Сфера | `model.sphere` | `a_boolean_needs_two_bodies`, `a_stale_proposal_is_played_again_and_a_rejected_one_leaves_nothing` |
| Конус | `model.cone` | `the_remaining_commands_do_what_they_say` |
| Тор | `model.torus` | `the_remaining_commands_do_what_they_say` |
| Объединить | `model.union` | `a_boolean_needs_two_bodies`, `the_toolbar_places_a_box_and_dims_what_cannot_run` |
| Вычесть | `model.subtract` | `bodies_are_made_combined_undone_and_saved`, `a_proposal_is_shown_compared_and_accepted_as_one_step` |
| Пересечь | `model.intersect` | `the_remaining_commands_do_what_they_say` |
| Эскиз | `sketch.new` | `a_sketch_is_drawn_sized_and_left`, `a_sketch_is_extruded_from_the_window_as_one_step` |
| Линия в пространстве | `sketch.space-line` | `a_line_in_space_is_drawn_by_clicks` |
| Выдавить | `model.extrude` | `a_sketch_is_extruded_from_the_window_as_one_step`, `a_lesson_moves_on_as_its_steps_are_done_and_remembers_where_it_was` |
| Повернуть | `model.revolve` | `a_sketch_is_extruded_from_the_window_as_one_step` |
| Протяжка | `model.sweep` | `a_sweep_and_a_loft_are_made_from_the_model_menu` |
| Лофт | `model.loft` | `a_sweep_and_a_loft_are_made_from_the_model_menu` |
| Скругление | `model.fillet` | `a_picked_edge_is_rounded_from_the_card`, `a_lesson_moves_on_as_its_steps_are_done_and_remembers_where_it_was` |
| Фаска | `model.chamfer` | `the_toolbar_places_a_box_and_dims_what_cannot_run`, `the_interface_is_scaled_and_tools_are_taken_off_the_rail` |
| Оболочка | `model.shell` | `a_body_is_shelled_and_patterned_from_the_card`, `a_tool_starts_from_the_value_it_was_last_confirmed_with` |
| Отверстие | `model.hole` | `a_hole_is_drilled_into_the_selected_face`, `faces_are_offset_drafted_and_a_hole_deleted_from_the_model_menu` |
| Зеркало | `model.mirror` | `the_remaining_commands_do_what_they_say` |
| Массив | `model.pattern` | `a_body_is_shelled_and_patterned_from_the_card`, `a_pattern_is_spaced_and_counted_by_its_arrows` |
| Библиотека деталей | `model.parts` | `a_part_comes_from_the_library_and_its_card_changes_it_in_place`, `a_document_saved_as_a_blank_goes_in_from_my_blanks_and_its_card_sets_a_parameter` |
| Рама из профилей | `model.frame` | `a_frame_is_put_on_the_last_sketch_in_space_with_its_cut_list` |
| Скрипт | `model.script` | `a_script_goes_in_as_a_step_whose_card_sets_its_parameter`, `an_endless_script_is_stopped_and_the_window_keeps_drawing` |
| Найти команду | `app.find-command` | `a_saved_script_is_found_by_name_and_runs_on_the_document` |
| Масштаб | `model.scale` | `a_body_is_copied_scaled_split_and_cut_through_from_the_model_menu` |
| Копия | `model.copy` | `report_a_problem_shows_a_redacted_report`, `a_body_is_copied_scaled_split_and_cut_through_from_the_model_menu` |
| Разрезать объект | `model.split` | `a_body_is_copied_scaled_split_and_cut_through_from_the_model_menu` |
| Повернуть объект | `model.rotate` | `the_remaining_commands_do_what_they_say` |
| Вытянуть грань | `model.push_pull` | `a_face_arrow_dragged_10_mm_pulls_the_face_like_the_command`, `an_edge_grip_rounds_one_way_and_chamfers_the_other_and_push_pull_and_move_are_in_the_menu` |
| Перенос по оси | `model.move` | `an_edge_grip_rounds_one_way_and_chamfers_the_other_and_push_pull_and_move_are_in_the_menu`, `objects_are_renamed_grouped_frozen_pinned_and_deleted_from_the_tree` |
| Сместить грани | `model.offset_faces` | `faces_are_offset_drafted_and_a_hole_deleted_from_the_model_menu`, `what_broke_in_the_trial_stays_fixed` |
| Удалить грань | `model.delete_faces` | `faces_are_offset_drafted_and_a_hole_deleted_from_the_model_menu`, `what_broke_in_the_trial_stays_fixed` |
| Переместить отверстие | `model.move_hole` | `what_broke_in_the_trial_stays_fixed` |
| Уклон | `model.draft` | `faces_are_offset_drafted_and_a_hole_deleted_from_the_model_menu` |
| Вспомогательная плоскость | `model.plane` | `a_construction_plane_from_the_menu_takes_a_sketch_and_can_be_deleted` |
| Вспомогательная ось | `model.axis` | `a_construction_plane_from_the_menu_takes_a_sketch_and_can_be_deleted` |
| Настройки | `app.settings` | `the_file_menu_lists_commands_with_shortcuts`, `menus_and_dialogs_fit_a_small_window` |
| Выход | `app.quit` | открывает системный диалог, в тестах не запускается |
| Проверить обновления | `app.check-updates` | `help_menu_opens_about_and_the_update_setting_is_saved`, `a_file_of_a_newer_shapeit_opens_to_view_only` |
| Уроки | `app.lessons` | `a_lesson_moves_on_as_its_steps_are_done_and_remembers_where_it_was`, `the_start_screen_fills_the_window_and_leaves_with_the_first_command` |
| О программе ShapeIt | `app.about` | `help_menu_opens_about_and_the_update_setting_is_saved` |
| Справка | `app.help` | `help_menu_opens_about_and_the_update_setting_is_saved`, `report_a_problem_shows_a_redacted_report` |
| Сообщить о проблеме | `app.report-problem` | `report_a_problem_shows_a_redacted_report` |
| Экспорт настроек | `app.export-settings` | открывает системный диалог, в тестах не запускается |
| Импорт настроек | `app.import-settings` | открывает системный диалог, в тестах не запускается |
| Вписать в окно | `view.frame` | `the_view_is_cut_open_and_the_cut_is_picked_through_and_carried`, `the_ruler_measures_between_two_picks_and_hidden_things_are_listed` |
| Спереди | `view.front` | `the_view_is_cut_open_and_the_cut_is_picked_through_and_carried` |
| Сзади | `view.back` | `the_remaining_commands_do_what_they_say` |
| Справа | `view.right` | `the_remaining_commands_do_what_they_say` |
| Слева | `view.left` | `the_remaining_commands_do_what_they_say` |
| Сверху | `view.top` | `view_commands_turn_the_camera`, `a_lesson_moves_on_as_its_steps_are_done_and_remembers_where_it_was` |
| Снизу | `view.bottom` | `the_remaining_commands_do_what_they_say` |
| Изометрия | `view.isometric` | `the_remaining_commands_do_what_they_say` |
| Перспектива или ортогональ | `view.projection` | `the_remaining_commands_do_what_they_say` |
| Разрез | `view.section` | `the_drawing_window_shows_fixes_exports_and_keeps_the_sheet`, `a_sketch_is_started_on_the_cut` |
| Только выбранное | `view.isolate` | `the_remaining_commands_do_what_they_say` |
| Остальное прозрачно | `view.see-through` | `the_remaining_commands_do_what_they_say` |
| Вид на грань | `view.normal-to` | `the_view_flies_to_a_face_and_turns_round_what_is_dragged` |
| Клавиши | `app.shortcuts` | `the_sheet_of_keys_changes_them_and_the_new_key_works` |
| Линейка | `view.measure` | `the_ruler_measures_between_two_picks_and_hidden_things_are_listed`, `the_sheet_of_keys_changes_them_and_the_new_key_works` |
| Чат | `view.chat` | `without_a_model_the_chat_explains_how_to_set_it_up`, `serve_shows_the_window_in_a_browser_and_takes_its_input` |
