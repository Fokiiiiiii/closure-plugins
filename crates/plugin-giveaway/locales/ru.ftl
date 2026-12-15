module-description = Розыгрыши: кнопка для участия и выбор победителей, когда время истекает.
command-giveaway = giveaway
    .description = Провести розыгрыш
subcommand-giveaway-start = start
    .description = Начать розыгрыш с кнопкой для участия
subcommand-giveaway-end = end
    .description = Завершить розыгрыш сейчас и выбрать победителей
subcommand-giveaway-reroll = reroll
    .description = Выбрать новых победителей завершённого розыгрыша
option-giveaway-start-prize = prize
    .description = Что разыгрывается
option-giveaway-start-duration = duration
    .description = Сколько длится: 30m, 2h или 1d
option-giveaway-start-winners = winners
    .description = Число победителей; если не указано — 1
option-giveaway-start-channel = channel
    .description = Куда публиковать; если не указано — сюда
option-giveaway-end-message = message
    .description = ID сообщения розыгрыша
option-giveaway-reroll-message = message
    .description = ID сообщения розыгрыша
permission-giveaway-manage = Начинать, завершать и перевыбирать розыгрыши
giveaway-enter = Участвовать
giveaway-open =
    Нажмите кнопку, чтобы участвовать.
    Завершится { $ends }
    Победителей: { $winners }
    Организатор: { $host }
giveaway-ended-winners =
    Завершён.
    Победители: { $winners }
    Организатор: { $host }
giveaway-ended-nobody =
    Завершён. Никто не участвовал.
    Организатор: { $host }
giveaway-won = Поздравляем, { $winners }! Вы выиграли **{ $prize }**.
giveaway-redrawn = Новые победители розыгрыша **{ $prize }**: { $winners }
giveaway-joined = Вы участвуете. Участников сейчас: { $count }.
giveaway-left = Вы больше не участвуете в розыгрыше.
giveaway-over = Этот розыгрыш завершён.
giveaway-started = Розыгрыш начат: { $link }
giveaway-bad-duration = Укажите время, например 30m, 2h или 1d, от минуты до 30 дней.
giveaway-bad-winners = Число победителей — от 1 до { $max }.
giveaway-not-found = На этом сообщении нет розыгрыша.
giveaway-not-over = Этот розыгрыш ещё идёт; сначала завершите его.
giveaway-ended = Розыгрыш завершён.
giveaway-no-entries = Никто не участвовал, поэтому выбирать некого.
giveaway-failed = Сейчас не получилось. Повторите попытку чуть позже.
