#![cfg(test)]
use soroban_sdk::{
    testutils::{Address as _, Events, MockAuth, MockAuthInvoke},
    vec, Address, Env, IntoVal, Symbol, Val, Vec,
};

use crate::{RegistryError, StrategiesRegistry, StrategiesRegistryClient};

fn setup<'a>() -> (Env, StrategiesRegistryClient<'a>, Address) {
    let e = Env::default();
    let owner = Address::generate(&e);
    let id = e.register(StrategiesRegistry, (owner.clone(),));
    let client = StrategiesRegistryClient::new(&e, &id);
    (e, client, owner)
}

/// Authorizes only `signer`, and only for this call.
fn sign(
    e: &Env,
    client: &StrategiesRegistryClient,
    signer: &Address,
    fn_name: &str,
    args: Vec<Val>,
) {
    e.mock_auths(&[MockAuth {
        address: signer,
        invoke: &MockAuthInvoke {
            contract: &client.address,
            fn_name,
            args,
            sub_invokes: &[],
        },
    }]);
}

#[test]
fn owner_registers_and_unregisters() {
    let (e, client, owner) = setup();
    let (a, b) = (Address::generate(&e), Address::generate(&e));
    assert_eq!(client.owner(), owner);
    assert_eq!(client.strategies(), vec![&e]);

    e.mock_all_auths();
    client.register(&a);
    client.register(&b);
    assert_eq!(client.strategies(), vec![&e, a.clone(), b.clone()]);
    assert!(client.is_listed(&a) && client.is_listed(&b));

    client.unregister(&a);
    assert_eq!(client.strategies(), vec![&e, b.clone()]);
    assert!(!client.is_listed(&a) && client.is_listed(&b));

    client.register(&a);
    assert!(client.is_listed(&a));
}

#[test]
fn a_strategy_is_listed_once() {
    let (e, client, _) = setup();
    let a = Address::generate(&e);
    e.mock_all_auths();
    assert_eq!(client.try_unregister(&a), Err(Ok(RegistryError::NotListed)));
    client.register(&a);
    assert_eq!(
        client.try_register(&a),
        Err(Ok(RegistryError::AlreadyListed))
    );
}

#[test]
fn only_the_owner_changes_the_list_or_proposes() {
    let (e, client, owner) = setup();
    let (a, other) = (Address::generate(&e), Address::generate(&e));
    let args: Vec<Val> = vec![&e, a.into_val(&e)];

    for fn_name in ["register", "unregister", "propose_owner"] {
        let call = || match fn_name {
            "register" => client.try_register(&a).is_ok(),
            "unregister" => client.try_unregister(&a).is_ok(),
            _ => client.try_propose_owner(&a).is_ok(),
        };
        sign(&e, &client, &other, fn_name, args.clone());
        assert!(!call());
        sign(&e, &client, &owner, fn_name, args.clone());
        assert!(call());
    }
}

#[test]
fn ownership_moves_when_the_proposed_owner_accepts() {
    let (e, client, owner) = setup();
    let (first, second) = (Address::generate(&e), Address::generate(&e));
    assert_eq!(
        client.try_accept_owner(),
        Err(Ok(RegistryError::NoPendingOwner))
    );

    e.mock_all_auths();
    client.propose_owner(&first);
    client.propose_owner(&second);
    assert_eq!(client.owner(), owner);

    sign(&e, &client, &first, "accept_owner", vec![&e]);
    assert!(client.try_accept_owner().is_err());
    sign(&e, &client, &second, "accept_owner", vec![&e]);
    client.accept_owner();
    assert_eq!(client.owner(), second);
    assert_eq!(
        client.try_accept_owner(),
        Err(Ok(RegistryError::NoPendingOwner))
    );

    let a = Address::generate(&e);
    sign(&e, &client, &owner, "register", vec![&e, a.into_val(&e)]);
    assert!(client.try_register(&a).is_err());
    sign(&e, &client, &second, "register", vec![&e, a.into_val(&e)]);
    client.register(&a);
}

#[test]
fn each_change_emits_an_event() {
    let (e, client, _) = setup();
    let a = Address::generate(&e);
    e.mock_all_auths();

    let last = |name: &str, address: &Address| {
        let expected = (
            client.address.clone(),
            ("StrategiesRegistry", Symbol::new(&e, name)).into_val(&e),
            address.into_val(&e),
        );
        assert_eq!(e.events().all(), vec![&e, expected]);
    };
    client.register(&a);
    last("register", &a);
    client.unregister(&a);
    last("unregister", &a);
    client.propose_owner(&a);
    last("proposed", &a);
    client.accept_owner();
    last("owner", &a);
}
