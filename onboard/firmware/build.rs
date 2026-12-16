fn main() {
    // Mudar a frase ou o tipo de veículo tem de recompilar.
    println!("cargo:rerun-if-env-changed=BOITATA_KEY");
    println!("cargo:rerun-if-env-changed=BOITATA_CLASS");
    let class = std::env::var("BOITATA_CLASS").unwrap_or_default();
    assert!(matches!(class.as_str(), "" | "foguete" | "sonda"), "BOITATA_CLASS: use foguete ou sonda (recebido {class:?})");
    if std::env::var("BOITATA_KEY").unwrap_or_default().is_empty() {
        println!("cargo:warning=sem BOITATA_KEY: o veículo aceita comandos de qualquer estação com a chave de fábrica");
    }
}
