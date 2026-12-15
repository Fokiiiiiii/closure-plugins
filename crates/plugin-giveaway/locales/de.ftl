module-description = Gewinnspiele: ein Button zum Teilnehmen, und die Gewinner werden gezogen, wenn die Zeit abgelaufen ist.
command-giveaway = giveaway
    .description = Ein Gewinnspiel veranstalten
subcommand-giveaway-start = start
    .description = Ein Gewinnspiel mit einem Button zum Teilnehmen starten
subcommand-giveaway-end = end
    .description = Ein Gewinnspiel jetzt beenden und die Gewinner ziehen
subcommand-giveaway-reroll = reroll
    .description = Neue Gewinner eines beendeten Gewinnspiels ziehen
option-giveaway-start-prize = prize
    .description = Was verlost wird
option-giveaway-start-duration = duration
    .description = Wie lange es läuft: 30m, 2h oder 1d
option-giveaway-start-winners = winners
    .description = Wie viele Gewinner; ohne Angabe 1
option-giveaway-start-channel = channel
    .description = Wo gepostet wird; ohne Angabe hier
option-giveaway-end-message = message
    .description = Die ID der Nachricht des Gewinnspiels
option-giveaway-reroll-message = message
    .description = Die ID der Nachricht des Gewinnspiels
permission-giveaway-manage = Gewinnspiele starten, beenden und neu ziehen
giveaway-enter = Teilnehmen
giveaway-open =
    Drück den Button, um teilzunehmen.
    Endet { $ends }
    Gewinner: { $winners }
    Veranstaltet von { $host }
giveaway-ended-winners =
    Beendet.
    Gewinner: { $winners }
    Veranstaltet von { $host }
giveaway-ended-nobody =
    Beendet. Niemand hat teilgenommen.
    Veranstaltet von { $host }
giveaway-won = Glückwunsch { $winners }! Du hast **{ $prize }** gewonnen.
giveaway-redrawn = Neue Gewinner für **{ $prize }**: { $winners }
giveaway-joined = Du bist dabei. Bisher { $count } Teilnehmer.
giveaway-left = Du nimmst nicht mehr am Gewinnspiel teil.
giveaway-over = Dieses Gewinnspiel ist vorbei.
giveaway-started = Das Gewinnspiel läuft: { $link }
giveaway-bad-duration = Gib eine Zeit wie 30m, 2h oder 1d an, von einer Minute bis zu 30 Tagen.
giveaway-bad-winners = Es sind 1 bis { $max } Gewinner möglich.
giveaway-not-found = Zu dieser Nachricht gibt es kein Gewinnspiel.
giveaway-not-over = Dieses Gewinnspiel läuft noch; beende es zuerst.
giveaway-ended = Das Gewinnspiel ist vorbei.
giveaway-no-entries = Niemand hat teilgenommen, also gibt es niemanden zu ziehen.
giveaway-failed = Das hat gerade nicht geklappt. Versuch es gleich noch einmal.
