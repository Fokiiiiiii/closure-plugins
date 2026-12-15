module-description = Sorteos: un botón para participar y ganadores elegidos al acabar el tiempo.
command-giveaway = giveaway
    .description = Organiza un sorteo
subcommand-giveaway-start = start
    .description = Inicia un sorteo con un botón para participar
subcommand-giveaway-end = end
    .description = Termina un sorteo ahora y elige a sus ganadores
subcommand-giveaway-reroll = reroll
    .description = Elige nuevos ganadores de un sorteo terminado
option-giveaway-start-prize = prize
    .description = Qué se sortea
option-giveaway-start-duration = duration
    .description = Cuánto dura: 30m, 2h o 1d
option-giveaway-start-winners = winners
    .description = Cuántos ganadores; 1 si se omite
option-giveaway-start-channel = channel
    .description = Dónde publicarlo; aquí si se omite
option-giveaway-end-message = message
    .description = El ID del mensaje del sorteo
option-giveaway-reroll-message = message
    .description = El ID del mensaje del sorteo
permission-giveaway-manage = Iniciar, terminar y volver a sortear sorteos
giveaway-enter = Participar
giveaway-open =
    Pulsa el botón para participar.
    Termina { $ends }
    Ganadores: { $winners }
    Organizado por { $host }
giveaway-ended-winners =
    Terminado.
    Ganadores: { $winners }
    Organizado por { $host }
giveaway-ended-nobody =
    Terminado. Nadie participó.
    Organizado por { $host }
giveaway-won = ¡Felicidades, { $winners }! Ganaste **{ $prize }**.
giveaway-redrawn = Nuevos ganadores de **{ $prize }**: { $winners }
giveaway-joined = Ya estás participando. Participantes hasta ahora: { $count }.
giveaway-left = Ya no participas en el sorteo.
giveaway-over = Ese sorteo ya terminó.
giveaway-started = El sorteo está en marcha: { $link }
giveaway-bad-duration = Indica un tiempo como 30m, 2h o 1d, de un minuto a 30 días.
giveaway-bad-winners = Los ganadores van de 1 a { $max }.
giveaway-not-found = No hay ningún sorteo en ese mensaje.
giveaway-not-over = Ese sorteo sigue activo; termínalo primero.
giveaway-ended = El sorteo terminó.
giveaway-no-entries = Nadie ha participado, así que no hay a quién sortear.
giveaway-failed = Eso no funcionó en este momento. Vuelve a intentarlo en un rato.
