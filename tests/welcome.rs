use laravel::testing::prelude::*;

#[laravel::test]
async fn guest_is_redirected_to_the_pear_login(app: Application) {
    app.get("/").await.assert_redirect_to("/system/passport/login?next=%2F");
}
