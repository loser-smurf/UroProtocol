// Starts the Web Worker and prints its timings. No network besides this server.
const out = document.getElementById('out');
const state = document.getElementById('state');
const button = document.getElementById('run');

button.addEventListener('click', () => {
    button.disabled = true;
    state.textContent = 'running…';
    out.textContent = '';
    const worker = new Worker('worker.js', { type: 'module' });
    worker.onmessage = ({ data }) => {
        if (data.log) out.textContent += data.log + '\n';
        if (data.done || data.error) {
            if (data.error) out.textContent += 'ERROR: ' + data.error + '\n';
            state.textContent = data.error ? 'failed' : 'done';
            button.disabled = false;
            worker.terminate();
        }
    };
    worker.onerror = (e) => {
        out.textContent += 'ERROR: ' + e.message + '\n';
        state.textContent = 'failed';
        button.disabled = false;
    };
    worker.postMessage({ runs: 3 });
});
