import { Head } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

interface SubmitEvent {
    field: Record<string, string>;
}

interface PearWidgets {
    use(modules: string[], ready: () => void): void;
    form: {
        render(): void;
        on(event: string, listener: (event: SubmitEvent) => boolean): void;
    };
    layer: { load(): number; close(id: number): void };
    button: { load(options: { elem: string }): { stop(done: () => void): void } };
    popup: {
        success(message: string, done: () => void): void;
        failure(message: string, done: () => void): void;
    };
}

declare global {
    interface Window {
        layui: PearWidgets;
        PearTheme?: { loginImage(): string | null };
    }
}

interface LoginProps {
    loginOptions?: { key: string; name: string; path: string }[];
    membership?: boolean;
}

export default function PearLogin({ loginOptions = [], membership = false }: LoginProps) {
    const csrfToken =
        typeof document === 'undefined'
            ? ''
            : (document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? '');
    const image = useRef<HTMLImageElement>(null);
    const [banner, setBanner] = useState(() =>
        typeof window === 'undefined' ? null : (window.PearTheme?.loginImage() ?? null),
    );
    useEffect(() => {
        const update = () => setBanner(window.PearTheme?.loginImage() ?? null);
        update();
        document.addEventListener('pear:theme', update);
        return () => document.removeEventListener('pear:theme', update);
    }, []);
    useEffect(() => {
        if (window.top && window.top !== window.self) {
            window.top.location.reload();
            return;
        }
        const captcha = image.current;
        if (!captcha) return;
        const widgets = window.layui;
        let interval: number | undefined;
        let active = true;
        const refresh = () => {
            captcha.src = '/system/passport/getCaptcha?' + Math.random();
        };
        const restart = () => {
            window.clearInterval(interval);
            refresh();
            interval = window.setInterval(refresh, 30_000);
        };
        widgets.use(['form', 'button', 'popup', 'layer'], () => {
            if (!active) return;
            widgets.form.render();
            interval = window.setInterval(refresh, 30_000);
            captcha.addEventListener('click', restart);
            widgets.form.on('submit(login)', (event) => {
                const spinner = widgets.layer.load();
                const button = widgets.button.load({ elem: '.login' });
                const csrf = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? '';
                void fetch('/system/passport/login', {
                    method: 'POST',
                    headers: { 'X-CSRF-TOKEN': csrf },
                    body: new URLSearchParams(event.field),
                })
                    .then(async (response) => {
                        if (!response.ok) throw new Error(response.statusText);
                        return (await response.json()) as { success: boolean; msg: string; redirect: string };
                    })
                    .then((result) => {
                        widgets.layer.close(spinner);
                        button.stop(() => {
                            if (result.success)
                                widgets.popup.success(result.msg, () => {
                                    location.href = result.redirect;
                                });
                            else widgets.popup.failure(result.msg, restart);
                        });
                    })
                    .catch(() => {
                        widgets.layer.close(spinner);
                        button.stop(() => widgets.popup.failure('登录请求失败', restart));
                    });
                return false;
            });
        });
        return () => {
            active = false;
            window.clearInterval(interval);
            captcha.removeEventListener('click', restart);
        };
    }, []);
    return (
        <>
            <Head title="登录" />
            <div className="login-page" style={{ backgroundImage: 'url(/static/system/admin/images/background.svg)' }}>
                <div className="layui-row">
                    <div className="layui-col-sm6 login-bg layui-hide-xs">
                        <img
                            className="login-bg-img"
                            src={banner ?? '/static/system/admin/images/banner.png'}
                            onError={() => setBanner(null)}
                            alt=""
                        />
                    </div>
                    <div className="layui-col-sm6 layui-col-xs12 login-form">
                        <div className="layui-form">
                            <div className="form-center">
                                <div className="form-center-box">
                                    <div className="top-log-title">
                                        <img
                                            className="top-log"
                                            src="/static/system/admin/images/logo-vue.png"
                                            alt=""
                                        />
                                        <span>Pear Admin 4.0</span>
                                    </div>
                                    <div className="top-desc">以 超 乎 想 象 的 速 度 构 建 内 部 工 具</div>
                                    <div style={{ marginTop: 30 }}>
                                        <div className="layui-form-item">
                                            <div className="layui-input-wrap">
                                                <div className="layui-input-prefix">
                                                    <i className="layui-icon layui-icon-username"></i>
                                                </div>
                                                <input
                                                    lay-verify="required"
                                                    placeholder="用户名或邮箱"
                                                    autoComplete="username"
                                                    name="username"
                                                    className="layui-input"
                                                />
                                            </div>
                                        </div>
                                        <div className="layui-form-item">
                                            <div className="layui-input-wrap">
                                                <div className="layui-input-prefix">
                                                    <i className="layui-icon layui-icon-password"></i>
                                                </div>
                                                <input
                                                    type="password"
                                                    name="password"
                                                    lay-verify="required|confirmPassword"
                                                    placeholder="密码"
                                                    autoComplete="current-password"
                                                    className="layui-input"
                                                    lay-affix="eye"
                                                />
                                            </div>
                                        </div>
                                        <div className="tab-log-verification">
                                            <div className="verification-text">
                                                <div className="layui-input-wrap">
                                                    <div className="layui-input-prefix">
                                                        <i className="layui-icon layui-icon-auz"></i>
                                                    </div>
                                                    <input
                                                        lay-verify="required"
                                                        defaultValue=""
                                                        placeholder="验证码"
                                                        autoComplete="off"
                                                        name="captcha"
                                                        className="layui-input"
                                                    />
                                                </div>
                                            </div>
                                            <img
                                                ref={image}
                                                id="captchaImage"
                                                src="/system/passport/getCaptcha"
                                                alt="验证码，点击更换"
                                                className="verification-img"
                                            />
                                        </div>
                                        <div className="layui-form-item">
                                            <div className="remember-passsword">
                                                <div className="remember-cehcked">
                                                    <input
                                                        type="checkbox"
                                                        name="remember-me"
                                                        lay-skin="primary"
                                                        title="自动登录"
                                                    />
                                                </div>
                                            </div>
                                        </div>
                                        <div className="login-btn">
                                            <button
                                                type="button"
                                                lay-submit=""
                                                lay-filter="login"
                                                className="layui-btn login"
                                            >
                                                登 录
                                            </button>
                                        </div>
                                        {loginOptions.length > 0 && (
                                            <div
                                                className="account-login-options"
                                                style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginTop: 18 }}
                                            >
                                                {loginOptions.map((option) => (
                                                    <form
                                                        key={option.key}
                                                        method="post"
                                                        action={option.path}
                                                        style={{ minWidth: 0, maxWidth: '100%' }}
                                                    >
                                                        <input type="hidden" name="_token" value={csrfToken} />
                                                        <button
                                                            type="submit"
                                                            className="layui-btn layui-btn-primary"
                                                            style={{
                                                                maxWidth: '100%',
                                                                height: 'auto',
                                                                whiteSpace: 'normal',
                                                                overflowWrap: 'anywhere',
                                                                lineHeight: 1.5,
                                                                paddingBlock: 7,
                                                            }}
                                                        >
                                                            {option.name} 登录
                                                        </button>
                                                    </form>
                                                ))}
                                            </div>
                                        )}
                                        <div className="other-login">
                                            <a href="/account/forgot">忘记密码</a>
                                            {membership && (
                                                <a href="/membership/register" className="greenText">
                                                    注册账号
                                                </a>
                                            )}
                                        </div>
                                    </div>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </>
    );
}
