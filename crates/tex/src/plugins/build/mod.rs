named_enum! {
    /// Build systems recognized by satex: what a `latexmkrc` or `Makefile`
    /// beside the document turns out to be. Named in
    /// [`crate::plugins::Plugins::build`].
    #[derive(Clone, Copy)]
    pub enum BuildSystem {
        Latexmk => "latexmk",
        Make => "make",
        Tectonic => "tectonic",
        Arara => "arara",
    }
}
