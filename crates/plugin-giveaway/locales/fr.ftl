module-description = Giveaways : un bouton pour participer, et des gagnants tirés au sort à la fin.
command-giveaway = giveaway
    .description = Organiser un giveaway
subcommand-giveaway-start = start
    .description = Lancer un giveaway avec un bouton pour participer
subcommand-giveaway-end = end
    .description = Terminer un giveaway maintenant et tirer ses gagnants
subcommand-giveaway-reroll = reroll
    .description = Tirer de nouveaux gagnants d'un giveaway terminé
option-giveaway-start-prize = prize
    .description = Ce qui est à gagner
option-giveaway-start-duration = duration
    .description = Durée : 30m, 2h ou 1d
option-giveaway-start-winners = winners
    .description = Nombre de gagnants ; 1 si omis
option-giveaway-start-channel = channel
    .description = Où publier ; ici si omis
option-giveaway-end-message = message
    .description = L'identifiant du message du giveaway
option-giveaway-reroll-message = message
    .description = L'identifiant du message du giveaway
permission-giveaway-manage = Lancer, terminer et retirer au sort des giveaways
giveaway-enter = Participer
giveaway-open =
    Appuie sur le bouton pour participer.
    Fin { $ends }
    Gagnants : { $winners }
    Organisé par { $host }
giveaway-ended-winners =
    Terminé.
    Gagnants : { $winners }
    Organisé par { $host }
giveaway-ended-nobody =
    Terminé. Personne n'a participé.
    Organisé par { $host }
giveaway-won = Félicitations { $winners } ! Tu as gagné **{ $prize }**.
giveaway-redrawn = Nouveaux gagnants pour **{ $prize }** : { $winners }
giveaway-joined = Tu participes. { $count } participants pour l'instant.
giveaway-left = Tu ne participes plus au giveaway.
giveaway-over = Ce giveaway est terminé.
giveaway-started = Le giveaway est lancé : { $link }
giveaway-bad-duration = Indique une durée comme 30m, 2h ou 1d, entre une minute et 30 jours.
giveaway-bad-winners = Le nombre de gagnants va de 1 à { $max }.
giveaway-not-found = Il n'y a aucun giveaway sur ce message.
giveaway-not-over = Ce giveaway est toujours en cours ; termine-le d'abord.
giveaway-ended = Le giveaway est terminé.
giveaway-no-entries = Personne n'a participé, il n'y a donc personne à tirer au sort.
giveaway-failed = Cela n'a pas fonctionné. Réessaie dans un instant.
