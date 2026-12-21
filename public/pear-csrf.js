// Pear widgets send writes through XMLHttpRequest, including multipart uploads.
(() => {
    const open = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function (method, url, ...args) {
        open.call(this, method, url, ...args);
        if (!/^(GET|HEAD|OPTIONS)$/i.test(method) && new URL(url, location.href).origin === location.origin) {
            const token = document.querySelector('meta[name="csrf-token"]')?.content;
            if (token) this.setRequestHeader('X-CSRF-TOKEN', token);
        }
    };
})();
