module-description = Sorteios: um botão para participar e vencedores sorteados quando o tempo acaba.
command-giveaway = giveaway
    .description = Fazer um sorteio
subcommand-giveaway-start = start
    .description = Iniciar um sorteio com um botão para participar
subcommand-giveaway-end = end
    .description = Encerrar um sorteio agora e sortear os vencedores
subcommand-giveaway-reroll = reroll
    .description = Sortear novos vencedores de um sorteio encerrado
option-giveaway-start-prize = prize
    .description = O que está sendo sorteado
option-giveaway-start-duration = duration
    .description = Quanto tempo dura: 30m, 2h ou 1d
option-giveaway-start-winners = winners
    .description = Quantos vencedores; 1 se não for informado
option-giveaway-start-channel = channel
    .description = Onde publicar; aqui se não for informado
option-giveaway-end-message = message
    .description = O ID da mensagem do sorteio
option-giveaway-reroll-message = message
    .description = O ID da mensagem do sorteio
permission-giveaway-manage = Iniciar, encerrar e sortear novamente sorteios
giveaway-enter = Participar
giveaway-open =
    Pressione o botão para participar.
    Termina { $ends }
    Vencedores: { $winners }
    Organizado por { $host }
giveaway-ended-winners =
    Encerrado.
    Vencedores: { $winners }
    Organizado por { $host }
giveaway-ended-nobody =
    Encerrado. Ninguém participou.
    Organizado por { $host }
giveaway-won = Parabéns, { $winners }! Você ganhou **{ $prize }**.
giveaway-redrawn = Novos vencedores de **{ $prize }**: { $winners }
giveaway-joined = Você está participando. { $count } participantes até agora.
giveaway-left = Você saiu do sorteio.
giveaway-over = Esse sorteio já acabou.
giveaway-started = O sorteio está no ar: { $link }
giveaway-bad-duration = Informe um tempo como 30m, 2h ou 1d, de um minuto a 30 dias.
giveaway-bad-winners = O número de vencedores vai de 1 a { $max }.
giveaway-not-found = Não há sorteio nessa mensagem.
giveaway-not-over = Esse sorteio ainda está em andamento; encerre-o primeiro.
giveaway-ended = O sorteio acabou.
giveaway-no-entries = Ninguém participou, então não há quem sortear.
giveaway-failed = Isso não funcionou agora. Tente novamente em instantes.
