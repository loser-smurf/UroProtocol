<script lang="ts">
    // How UroProtocol works, for users: a canvas board (the same `.canvas` file opens in Obsidian)
    // and the same content as text. Static: no requests, no secrets.
    import CanvasBoard from '../docs/CanvasBoard.svelte';

    // One canvas per module (app/src/docs/modules/NN.canvas; they open in Obsidian too).
    const files = import.meta.glob('../docs/modules/*.canvas', { query: '?raw', import: 'default', eager: true }) as Record<
        string,
        string
    >;
    const modules = Object.keys(files)
        .sort()
        .map((path) => {
            const source = files[path]!;
            const first = (JSON.parse(source) as { nodes: { type: string; label?: string }[] }).nodes.find(
                (n) => n.type === 'group',
            );
            const m = /^(\d+)\.\s*(.*)$/.exec(first?.label ?? '');
            // The diagram's group comes first and is labelled "N. Title — what it shows".
            const title = (m?.[2] ?? first?.label ?? path).replace(/\s+—.*$/, '');
            return { num: m?.[1] ?? '', title, source };
        });

    let mode: 'canvas' | 'text' = $state('canvas');
    let current = $state(0);
    const pools = [
        { amount: '1', deposit: '1.2272', fee: '0.05', loss: '≈ 0.20', pct: '≈ 20 %' },
        { amount: '10', deposit: '10.2272', fee: '0.05', loss: '≈ 0.20', pct: '≈ 2 %' },
        { amount: '50', deposit: '50.2272', fee: '0.15', loss: '≈ 0.30', pct: '≈ 0.6 %' },
        { amount: '100', deposit: '100.2272', fee: '0.30', loss: '≈ 0.45', pct: '≈ 0.45 %' },
        { amount: '1000', deposit: '1000.2272', fee: '3.00', loss: '≈ 3.15', pct: '≈ 0.32 %' },
    ];
    const people = ['Аня', 'Борис', 'Вика', 'Гоша'];
    const addresses = ['адрес A', 'адрес B', 'адрес C', 'адрес D'];
</script>

<div class="modes" role="tablist">
    <button class:active={mode === 'canvas'} onclick={() => (mode = 'canvas')} data-testid="docs-mode-canvas">Схема</button>
    <button class:active={mode === 'text'} onclick={() => (mode = 'text')} data-testid="docs-mode-text">Текстом</button>
</div>

{#if mode === 'canvas'}
    <div class="layout">
        <nav class="modules" aria-label="Модули" data-testid="docs-modules">
            {#each modules as m, i (m.num)}
                <button class:active={current === i} onclick={() => (current = i)} data-testid={`docs-module-${i}`}>
                    <span class="badge">{m.num}</span><span class="title">{m.title}</span>
                </button>
            {/each}
        </nav>
        {#key current}
            <CanvasBoard source={modules[current]!.source} />
        {/key}
    </div>
{:else}
<article class="docs" data-testid="docs">
    <header class="hero">
        <h2>Как работает UroProtocol</h2>
        <p class="lead">
            Сервис, который помогает перевести Gram так, чтобы <strong>никто не мог связать</strong>, откуда деньги
            пришли и куда ушли.
        </p>
        <p class="warn">Сейчас работает только в тестовой сети: только тестовые монеты, настоящие деньги не класть.</p>
        <nav class="toc" aria-label="Содержание">
            <a href="#idea">Идея</a>
            <a href="#deposit">Депозит</a>
            <a href="#withdraw">Вывод</a>
            <a href="#why">Почему не видно</a>
            <a href="#note">Где нота</a>
            <a href="#rules">Правила</a>
            <a href="#fees">Платежи</a>
            <a href="#example">Пример</a>
        </nav>
    </header>

    <section id="idea">
        <h3><span class="num">1</span>Идея: общая копилка</h3>
        <div class="grid three">
            <div class="tile blue">
                <div class="icon">🏦</div>
                <h4>Общая копилка</h4>
                <p>
                    Много людей кладут в неё <strong>одинаковые</strong> суммы, например по 1 Gram. Позже каждый может
                    забрать свою сумму <strong>на любой адрес</strong>. Монеты одинаковые, поэтому не видно, чья ушла
                    куда.
                </p>
            </div>
            <div class="tile red">
                <div class="icon">🎫</div>
                <h4>Нота: секретный чек</h4>
                <p>
                    При депозите создаётся нота. Кто держит ноту, тот и забирает деньги.
                    <strong>Потерял — деньги не вернуть. Кто-то увидел — может забрать.</strong> Храни как пароль от банка.
                </p>
            </div>
            <div class="tile green">
                <div class="icon">🧾</div>
                <h4>Доказательство вместо паспорта</h4>
                <p>
                    При выводе твоё устройство само считает <strong>математическое доказательство</strong>: «у меня есть
                    чек от одного из депозитов». Копилка проверяет его и платит, не узнавая, какой депозит твой. Один
                    чек работает один раз.
                </p>
            </div>
        </div>
    </section>

    <section id="deposit">
        <h3><span class="num">2</span>Положить деньги</h3>
        <ol class="steps">
            <li>
                <h4>Выбери копилку</h4>
                <p>1 · 10 · 50 · 100 · 1000 Gram. Чем больше людей в копилке, тем лучше ты в ней прячешься.</p>
            </li>
            <li>
                <h4>Создай ноту</h4>
                <p>
                    Нота сразу сохраняется <strong>в этом браузере, зашифрованной</strong>. Кнопка «скачать файл»
                    сделает запасную копию, это рекомендуется.
                </p>
            </li>
            <li>
                <h4>Отправь</h4>
                <p>
                    Нажми <strong>Deposit</strong> и подтверди в кошельке. Для копилки 1 Gram уходит
                    <strong>≈ 1.2272 Gram</strong>: номинал и плата сети.
                </p>
            </li>
            <li>
                <h4>Получи сдачу</h4>
                <p>Через несколько секунд ≈ 0.07 Gram вернётся на кошелёк. В копилке лежит ровно номинал.</p>
            </li>
            <li>
                <h4>Подожди</h4>
                <p>Лучше сутки и больше: чем дольше ждёшь и чем больше людей положили после тебя, тем сложнее тебя найти.</p>
            </li>
        </ol>
    </section>

    <section id="withdraw">
        <h3><span class="num">3</span>Забрать деньги</h3>
        <ol class="steps violet">
            <li>
                <h4>Выбери ноту</h4>
                <p>Вкладка <strong>Withdraw</strong>: нота из этого браузера или загруженный файл.</p>
            </li>
            <li>
                <h4>Новый адрес</h4>
                <p>Куда придут деньги. Лучше <strong>новый пустой</strong> кошелёк, не тот, с которого клал.</p>
            </li>
            <li>
                <h4>Как отправить</h4>
                <p>
                    <strong>Через релеер</strong>: кошелёк не нужен, адрес может быть пустым. <strong>Своим кошельком</strong>:
                    в сети будет виден твой кошелёк, это хуже для приватности.
                </p>
            </li>
            <li>
                <h4>Доказательство</h4>
                <p>Считается на твоём устройстве за пару секунд. Нота <strong>никуда не отправляется</strong>.</p>
            </li>
            <li>
                <h4>Готово</h4>
                <p>
                    Через релеер для копилки 1 Gram придёт <strong>0.95 Gram</strong>, своим кошельком
                    <strong>1 Gram</strong>. После вывода нота удаляется из браузера.
                </p>
            </li>
        </ol>
    </section>

    <section id="why">
        <h3><span class="num">4</span>Почему не видно, кто кому</h3>
        <figure class="mix">
            <svg viewBox="0 0 760 300" role="img" aria-labelledby="mix-title">
                <title id="mix-title">Четыре человека кладут в копилку, деньги уходят на четыре адреса; связи не видно</title>
                {#each people as p, i (p)}
                    <g>
                        <rect class="person" x="10" y={20 + i * 68} width="150" height="48" rx="10" />
                        <text class="label" x="85" y={50 + i * 68}>{p}</text>
                        <line class="flow" x1="160" y1={44 + i * 68} x2="300" y2="150" />
                    </g>
                {/each}
                <rect class="pool" x="300" y="80" width="160" height="140" rx="18" />
                <text class="label big" x="380" y="140">Копилка</text>
                <text class="label small" x="380" y="168">4 одинаковые монеты</text>
                {#each addresses as a, i (a)}
                    <g>
                        <line class="flow dashed" x1="460" y1="150" x2="600" y2={44 + i * 68} />
                        <rect class="addr" x="600" y={20 + i * 68} width="150" height="48" rx="10" />
                        <text class="label" x="675" y={50 + i * 68}>{a}</text>
                    </g>
                {/each}
                <text class="label q" x="530" y="135">?</text>
            </svg>
            <figcaption>
                В сети видно, <strong>кто положил</strong> и <strong>на какие адреса ушло</strong>, но не видно, кто на
                какой. Аня могла получить на любой из четырёх адресов, а в копилке из 1000 человек на любой из тысячи.
            </figcaption>
        </figure>
    </section>

    <section id="note">
        <h3><span class="num">5</span>Где хранится нота</h3>
        <div class="grid three">
            <div class="tile green">
                <div class="icon">🔐</div>
                <h4>В этом браузере</h4>
                <p>
                    Зашифрованной. Ключ создаётся в браузере, и прочитать его нельзя. На наши серверы нота
                    <strong>не уходит никогда</strong>.
                </p>
            </div>
            <div class="tile yellow">
                <div class="icon">💾</div>
                <h4>Файл (рекомендуется)</h4>
                <p>
                    Копия, которая не пропадёт. Без файла очистка данных сайта, приватное окно или потеря устройства =
                    <strong>потеря депозита</strong>.
                </p>
            </div>
            <div class="tile red">
                <div class="icon">⚠️</div>
                <h4>Кто получит устройство</h4>
                <p>
                    Тот сможет вывести сохранённые ноты и увидеть, какие депозиты твои. Поэтому после вывода нота
                    удаляется сама, а лишние ноты можно удалить кнопкой ✕.
                </p>
            </div>
        </div>
    </section>

    <section id="rules">
        <h3><span class="num">6</span>Правила, чтобы тебя не вычислили</h3>
        <div class="grid five">
            <div class="rule"><span>⏳</span><h4>Не спеши</h4><p>Положил и сразу забрал: легко связать по времени. Жди хотя бы сутки.</p></div>
            <div class="rule"><span>🆕</span><h4>Новый адрес</h4><p>Не выводи на кошелёк депозита и на связанные с ним.</p></div>
            <div class="rule"><span>👥</span><h4>Больше людей</h4><p>3 депозита в копилке: угадают с шансом 1 к 3. Приложение покажет размер.</p></div>
            <div class="rule"><span>💰</span><h4>Обычные суммы</h4><p>Необычная сумма рядом с депозитом тоже помогает связать.</p></div>
            <div class="rule"><span>🧅</span><h4>Tor / VPN</h4><p>Сервисы видят IP. Для полной приватности заходи через Tor или VPN.</p></div>
        </div>
        <div class="scroll">
        <table>
            <thead><tr><th>Кто</th><th>Видит</th><th>Не видит</th></tr></thead>
            <tbody>
                <tr><td>Все в блокчейне</td><td>что ты положил и что на адрес X пришли деньги</td><td>что это один и тот же человек</td></tr>
                <tr><td>Релеер</td><td>твой IP и время</td><td>твою ноту и твой депозит</td></tr>
                <tr><td>Сервер истории</td><td>что ты скачал список всех депозитов</td><td>какой из них твой</td></tr>
                <tr><td><strong>Только ты</strong></td><td>свою ноту</td><td>—</td></tr>
            </tbody>
        </table></div>
    </section>

    <section id="fees">
        <h3><span class="num">7</span>Зачем все эти платежи</h3>
        <div class="grid three">
            <div class="tile blue"><div class="icon">⛽</div><h4>Плата сети ≈ 0.14</h4><p>Сеть берёт плату за каждое действие. Чтобы записать депозит, копилке нужно 5 действий. Эти деньги получает сеть, а не мы.</p></div>
            <div class="tile blue"><div class="icon">🔙</div><h4>Сдача ≈ 0.07</h4><p>Сколько точно уйдёт, заранее не известно, поэтому копилка берёт с запасом и сразу возвращает лишнее. Так депозит никогда не застрянет.</p></div>
            <div class="tile blue"><div class="icon">🏠</div><h4>Хранение 0.01</h4><p>Сеть берёт аренду за хранение данных. Первые 100 депозитов оплачивают ≈ 100 лет, с 101-го эти 0.01 возвращаются.</p></div>
            <div class="tile blue"><div class="icon">🚚</div><h4>Комиссия релеера</h4><p>Он отправляет твой вывод за свой счёт. Взамен 0.3 % от суммы, но не меньше 0.05. Если сеть подорожает, комиссия чуть вырастет.</p></div>
            <div class="tile blue"><div class="icon">🎭</div><h4>Все платят одинаково</h4><p>Разные суммы выдали бы людей. Поэтому сумма депозита и комиссия у всех одинаковые, а неточная сумма возвращается.</p></div>
            <div class="tile blue"><div class="icon">🔐</div><h4>Никто не забирает себе</h4><p>У копилки нет владельца и админа: никто не может забрать деньги или поменять правила. Деньги выходят только по ноте.</p></div>
        </div>
    </section>

    <section id="example">
        <h3><span class="num">8</span>Пример: копилка 100 Gram</h3>
        <ol class="steps green">
            <li><h4>Отправляешь</h4><p><strong>100.2272</strong>: 100 номинал и 0.2272 на сеть и хранение, с запасом.</p></li>
            <li><h4>Сдача</h4><p>Возвращается <strong>≈ 0.0736</strong>. Реально уходит ≈ 0.15.</p></li>
            <li><h4>В копилке</h4><p>Ровно <strong>100</strong> твоих по ноте. Ждёшь сутки и больше.</p></li>
            <li><h4>Вывод через релеер</h4><p>Комиссия 0.3 % = <strong>0.3</strong>. Твой кошелёк не нужен.</p></li>
            <li><h4>Получаешь</h4><p>На новый адрес приходит <strong>99.7 Gram</strong>.</p></li>
        </ol>
        <div class="grid two">
            <div class="scroll">
            <table>
                <thead><tr><th></th><th>Через релеер</th><th>Своим кошельком</th></tr></thead>
                <tbody>
                    <tr><td>Отправил</td><td>100.2272</td><td>100.2272</td></tr>
                    <tr><td>Сдача</td><td>− 0.0736</td><td>− 0.0736</td></tr>
                    <tr><td>За вывод</td><td>0.3 из суммы</td><td>≈ 0.04 с кошелька</td></tr>
                    <tr><td>Пришло</td><td><strong>99.7</strong></td><td><strong>100</strong></td></tr>
                    <tr><td>Стоило</td><td><strong>≈ 0.45</strong></td><td><strong>≈ 0.19</strong>, но виден кошелёк</td></tr>
                </tbody>
            </table></div>
            <div class="scroll">
            <table>
                <thead><tr><th>Копилка</th><th>Депозит</th><th>Релеер</th><th>Потери</th><th>%</th></tr></thead>
                <tbody>
                    {#each pools as p (p.amount)}
                        <tr><td>{p.amount}</td><td>{p.deposit}</td><td>{p.fee}</td><td>{p.loss}</td><td>{p.pct}</td></tr>
                    {/each}
                </tbody>
            </table></div>
        </div>
        <p class="muted">
            Плата сети одинаковая для любой копилки, поэтому на крупных суммах она почти незаметна. Все суммы в Gram, по
            сегодняшним ценам сети; они могут немного меняться.
        </p>
    </section>
</article>
{/if}

<style>
    .layout {
        position: relative;
        left: 50%;
        width: min(1400px, calc(100vw - 32px));
        transform: translateX(-50%);
        margin-top: 1rem;
        display: grid;
        grid-template-columns: 250px minmax(0, 1fr);
        gap: 1rem;
        align-items: start;
    }
    .modules {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        position: sticky;
        top: 1rem;
    }
    .modules button {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        text-align: left;
        padding: 0.55rem 0.7rem;
        border-radius: 10px;
        line-height: 1.25;
    }
    .modules button.active {
        border-color: var(--accent);
        color: var(--accent);
        background: color-mix(in srgb, var(--accent) 8%, var(--card));
    }
    .badge {
        flex: none;
        display: inline-grid;
        place-items: center;
        width: 1.7rem;
        height: 1.7rem;
        border-radius: 50%;
        background: var(--line);
        color: var(--fg);
        font-size: 0.85rem;
        font-weight: 600;
    }
    .modules button.active .badge {
        background: var(--accent);
        color: #fff;
    }
    @media (max-width: 760px) {
        .layout {
            grid-template-columns: 1fr;
        }
        .modules {
            position: static;
            flex-direction: row;
            overflow-x: auto;
            padding-bottom: 0.3rem;
        }
        .modules button {
            flex: none;
        }
    }
    .modes {
        display: flex;
        gap: 0.4rem;
        margin-top: 1rem;
    }
    .modes button.active {
        border-color: var(--accent);
        color: var(--accent);
    }
    .docs {
        margin-top: 1rem;
    }
    .hero {
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 16px;
        padding: 1.5rem 1.5rem 1rem;
    }
    .hero h2 {
        margin: 0 0 0.5rem;
        font-size: 1.7rem;
    }
    .lead {
        font-size: 1.1rem;
        margin: 0 0 0.75rem;
    }
    .toc {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
        margin-top: 0.75rem;
    }
    .toc a {
        color: var(--accent);
        text-decoration: none;
        border: 1px solid var(--line);
        border-radius: 999px;
        padding: 0.2rem 0.75rem;
        font-size: 0.9rem;
    }
    .toc a:hover {
        border-color: var(--accent);
    }
    section {
        margin: 2rem 0;
        scroll-margin-top: 1rem;
    }
    h3 {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        font-size: 1.3rem;
        margin: 0 0 1rem;
    }
    .num {
        display: inline-grid;
        place-items: center;
        width: 2rem;
        height: 2rem;
        border-radius: 50%;
        background: var(--accent);
        color: #fff;
        font-size: 1rem;
        flex: none;
    }
    h4 {
        margin: 0.2rem 0 0.35rem;
        font-size: 1.02rem;
    }
    p {
        margin: 0;
    }
    .grid {
        display: grid;
        gap: 0.8rem;
    }
    .grid.two {
        grid-template-columns: 1fr;
        margin-top: 1rem;
    }
    .grid.three {
        grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    }
    .grid.five {
        grid-template-columns: repeat(auto-fit, minmax(128px, 1fr));
        margin-bottom: 1rem;
    }
    .tile,
    .rule {
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 14px;
        padding: 1rem;
        border-top-width: 4px;
    }
    .tile.blue {
        border-top-color: #4f7df0;
    }
    .tile.green {
        border-top-color: #2f9e5b;
    }
    .tile.red {
        border-top-color: #d9534f;
    }
    .tile.yellow {
        border-top-color: #e0a526;
    }
    .rule {
        border-top-color: #d9534f;
    }
    .icon,
    .rule span {
        font-size: 1.6rem;
    }
    .steps {
        list-style: none;
        counter-reset: step;
        padding: 0;
        margin: 0;
    }
    .steps li {
        counter-increment: step;
        position: relative;
        padding: 0 0 1.1rem 3.2rem;
    }
    .steps li::after {
        content: '';
        position: absolute;
        left: 1.05rem;
        top: 2.3rem;
        bottom: 0.2rem;
        width: 2px;
        background: var(--line);
    }
    .steps li:last-child::after {
        display: none;
    }
    .steps li::before {
        content: counter(step);
        position: absolute;
        top: 0;
        left: 0;
        width: 2.2rem;
        height: 2.2rem;
        border-radius: 50%;
        display: grid;
        place-items: center;
        background: #2f9e5b;
        color: #fff;
        font-weight: 600;
    }
    .steps.violet li::before {
        background: #7b5cd6;
    }
    .steps.green li::before {
        background: #2f9e5b;
    }
    .steps h4 {
        margin-top: 0.25rem;
    }
    .scroll {
        overflow-x: auto;
        border-radius: 14px;
    }
    .mix {
        margin: 0;
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 14px;
        padding: 1rem;
    }
    .mix svg {
        width: 100%;
        height: auto;
        display: block;
    }
    .mix figcaption {
        margin-top: 0.75rem;
    }
    .person {
        fill: #e8f0ff;
        stroke: #4f7df0;
    }
    .addr {
        fill: #e9f7ee;
        stroke: #2f9e5b;
    }
    .pool {
        fill: #fff4d6;
        stroke: #e0a526;
        stroke-width: 2;
    }
    .flow {
        stroke: var(--muted);
        stroke-width: 1.5;
    }
    .flow.dashed {
        stroke-dasharray: 6 5;
    }
    .label {
        fill: #1d1d1b;
        font-size: 16px;
        text-anchor: middle;
    }
    .label.big {
        font-size: 22px;
        font-weight: 600;
    }
    .label.small {
        font-size: 13px;
    }
    .label.q {
        fill: var(--bad);
        font-size: 34px;
        font-weight: 700;
    }
    table {
        width: 100%;
        border-collapse: collapse;
        background: var(--card);
        border: 1px solid var(--line);
        border-radius: 14px;
        overflow: hidden;
        font-size: 0.95rem;
    }
    th,
    td {
        text-align: left;
        padding: 0.5rem 0.7rem;
        border-bottom: 1px solid var(--line);
    }
    th {
        color: var(--muted);
        font-weight: 600;
    }
    tbody tr:last-child td {
        border-bottom: none;
    }
</style>
