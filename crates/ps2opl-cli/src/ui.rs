use std::env;

/// ANSI styling helper with automatic Windows VT100 + UTF-8 console activation
/// and `NO_COLOR` / `--no-color` support for systemd/plain-text environments.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub color: bool,
}

impl Theme {
    pub fn detect(no_color_flag: bool) -> Self {
        let env_no_color = env::var_os("NO_COLOR").is_some();
        let color = !no_color_flag && !env_no_color;
        if color {
            enable_console_utf8_and_vt();
        }
        Self { color }
    }

    pub fn c(&self, code: &'static str) -> &'static str {
        if self.color {
            code
        } else {
            ""
        }
    }

    pub fn reset(&self) -> &'static str {
        self.c("\x1b[0m")
    }
    pub fn bold(&self) -> &'static str {
        self.c("\x1b[1m")
    }
    pub fn white(&self) -> &'static str {
        self.c("\x1b[97m")
    }
    pub fn muted(&self) -> &'static str {
        self.c("\x1b[38;2;148;163;184m")
    }
    pub fn border(&self) -> &'static str {
        self.c("\x1b[38;2;51;65;85m")
    }
    pub fn ps2_cyan(&self) -> &'static str {
        self.c("\x1b[38;2;0;194;255m")
    }
    pub fn green(&self) -> &'static str {
        self.c("\x1b[38;2;74;222;128m")
    }
    pub fn yellow(&self) -> &'static str {
        self.c("\x1b[38;2;250;204;21m")
    }
    pub fn red(&self) -> &'static str {
        self.c("\x1b[38;2;248;113;113m")
    }
    pub fn pink(&self) -> &'static str {
        self.c("\x1b[38;2;244;114;182m")
    }
    pub fn sky(&self) -> &'static str {
        self.c("\x1b[38;2;96;165;250m")
    }

    pub fn print_banner(&self) {
        let r = self.reset();
        let b = self.bold();
        let g1 = self.c("\x1b[38;2;0;112;209m");
        let g2 = self.c("\x1b[38;2;0;142;228m");
        let g3 = self.c("\x1b[38;2;0;172;244m");
        let g4 = self.c("\x1b[38;2;0;198;255m");
        let g5 = self.c("\x1b[38;2;56;218;255m");

        println!();
        println!(
            "  {bd}╭──────────────────────────────────────────────────────────────────╮{r}",
            bd = self.border(),
            r = r
        );
        println!(
            "  {bd}│{r}  {g1}{b}██████╗ ███████╗██████╗      ██████╗ ██████╗ ██╗     {r}           {bd}│{r}",
            bd = self.border()
        );
        println!(
            "  {bd}│{r}  {g2}{b}██╔══██╗██╔════╝╚════██╗    ██╔═══██╗██╔══██╗██║     {r}           {bd}│{r}",
            bd = self.border()
        );
        println!(
            "  {bd}│{r}  {g3}{b}██████╔╝███████╗ █████╔╝    ██║   ██║██████╔╝██║     {r}  {gr}△{r} {rd}○{r}      {bd}│{r}",
            bd = self.border(),
            gr = self.green(),
            rd = self.red()
        );
        println!(
            "  {bd}│{r}  {g4}{b}██╔═══╝ ╚════██║██╔═══╝     ██║   ██║██╔═══╝ ██║     {r}  {sk}×{r} {pk}□{r}      {bd}│{r}",
            bd = self.border(),
            sk = self.sky(),
            pk = self.pink()
        );
        println!(
            "  {bd}│{r}  {g5}{b}██║     ███████║███████╗    ╚██████╔╝██║     ███████╗{r}           {bd}│{r}",
            bd = self.border()
        );
        println!(
            "  {bd}│{r}  {g5}{b}╚═╝     ╚══════╝╚══════╝     ╚═════╝ ╚═╝     ╚══════╝{r}           {bd}│{r}",
            bd = self.border()
        );
        println!(
            "  {bd}│{r}                                                                  {bd}│{r}",
            bd = self.border()
        );
        println!(
            "  {bd}│{r}  {w}{b}SERVER CLI{r} {cy}v2.0{r} {m}· UDPFS Ultra-Rápido + SMBv1 · {w}by Vlaeminck{r}     {bd}│{r}",
            bd = self.border(),
            w = self.white(),
            cy = self.ps2_cyan(),
            m = self.muted()
        );
        println!(
            "  {bd}╰──────────────────────────────────────────────────────────────────╯{r}",
            bd = self.border(),
            r = r
        );
        println!();
    }

    pub fn print_section_top(&self, title: &str) {
        let fill = 63usize.saturating_sub(title.chars().count());
        println!(
            "  {bd}╭─ {cy}{b}{title}{r} {bd}{line}╮{r}",
            bd = self.border(),
            cy = self.ps2_cyan(),
            b = self.bold(),
            r = self.reset(),
            line = "─".repeat(fill)
        );
    }

    pub fn print_section_bottom(&self) {
        println!(
            "  {bd}╰──────────────────────────────────────────────────────────────────╯{r}",
            bd = self.border(),
            r = self.reset()
        );
    }

    pub fn print_kv(&self, key: &str, val_colored: &str) {
        println!(
            "  {bd}│{r}  {m}{key:<12}{r} {val}",
            bd = self.border(),
            r = self.reset(),
            m = self.muted(),
            val = val_colored
        );
    }
}

#[cfg(windows)]
fn enable_console_utf8_and_vt() {
    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11i32 as u32
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    const CP_UTF8: u32 = 65001;

    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn GetConsoleMode(h_console_handle: isize, lp_mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: isize, dw_mode: u32) -> i32;
        fn SetConsoleOutputCP(w_code_page_id: u32) -> i32;
        fn SetConsoleCP(w_code_page_id: u32) -> i32;
    }

    unsafe {
        let _ = SetConsoleOutputCP(CP_UTF8);
        let _ = SetConsoleCP(CP_UTF8);
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h != 0 && h != -1 {
            let mut mode: u32 = 0;
            if GetConsoleMode(h, &mut mode) != 0 {
                let _ = SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

#[cfg(not(windows))]
fn enable_console_utf8_and_vt() {}
