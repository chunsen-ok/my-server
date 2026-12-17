use chrono_tz::Tz;

pub fn validate_username(username: &str) -> Result<(), &'static str> {
    let len = username.chars().count();
    if !(3..=32).contains(&len) {
        return Err("用户名长度需在 3 到 32 个字符之间");
    }
    if !username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err("用户名只能包含字母、数字以及 _ - .");
    }
    Ok(())
}

pub fn validate_password(password: &str) -> Result<(), &'static str> {
    let len = password.chars().count();
    if !(8..=128).contains(&len) {
        return Err("密码长度需在 8 到 128 个字符之间");
    }
    Ok(())
}

pub fn parse_timezone(tz_name: &str) -> Option<Tz> {
    tz_name.parse::<Tz>().ok()
}
