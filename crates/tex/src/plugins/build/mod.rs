named_enum! {
    #[derive(Clone, Copy)]
    pub enum BuildSystem {
        Latexmk => "latexmk",
        Make => "make",
        Tectonic => "tectonic",
        Arara => "arara",
    }
}
