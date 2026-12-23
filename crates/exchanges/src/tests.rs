use super::*;
struct TestCatalog;
#[async_trait]
impl InstrumentCatalog for TestCatalog {
    async fn instruments(&self) -> Result<Vec<Listing>> {
        Ok(vec![Listing {
            instrument: Instrument {
                venue: VenueId("fixture".into()),
                environment: Environment::Public,
                symbol: "AAABBB".into(),
                base: "AAA".into(),
                quote: "BBB".into(),
            },
            status: "HALT".into(),
            order_types: vec![],
            rules: vec![],
        }])
    }
}
struct Fixture(Descriptor);
impl Factory for Fixture {
    fn descriptor(&self) -> &Descriptor {
        &self.0
    }
    fn build(&self, _: Environment, _: &serde_json::Value) -> Result<Providers> {
        Ok(Providers {
            catalog: Some(Box::new(TestCatalog)),
            market: None,
            history: None,
            execution: None,
            account: None,
        })
    }
}
#[tokio::test]
async fn no_environment_fallback() {
    let mut registry = ExchangeRegistry::default();
    let id = VenueId("fixture".into());
    let factory = || {
        Box::new(Fixture(Descriptor {
            venue_id: id.clone(),
            name: "fixture".into(),
            version: "1".into(),
            environments: vec![Environment::Public, Environment::Demo],
            modes: vec![Mode::Paper, Mode::Demo],
            data: vec!["instruments".into()],
            order_types: vec![],
            limits: Default::default(),
            config_schema: Default::default(),
            secret_fields: vec![],
        }))
    };
    assert!(registry.register(factory()).is_ok());
    assert!(registry.register(factory()).is_err());
    assert_eq!(registry.catalog().len(), 1);
    assert!(registry.known("fixture"));
    assert!(!registry.known("test-c"));
    assert!(!registry.supports_interval("fixture", "1m"));
    let records = registry
        .public_catalog("fixture")
        .unwrap()
        .instruments()
        .await
        .unwrap();
    assert_eq!(records[0].instrument.venue, id);
    assert!(registry.public_catalog("not-registered").is_err());
    for (mode, env) in [
        (Mode::Live, Environment::Public),
        (Mode::Demo, Environment::Public),
        (Mode::Paper, Environment::Demo),
        (Mode::Backtest, Environment::Public),
        (Mode::Live, Environment::ProductionPrivate),
    ] {
        assert!(matches!(
            registry.resolve(&id, env, mode, &Default::default()),
            Err(Error::Unsupported)
        ));
    }
}
