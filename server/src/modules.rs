//! Las partes de la aplicación que cada clínica enciende o apaga.
//! Una parte nueva es un nombre más aquí y en la tabla `location_modules`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Module {
    /// Recibir y enviar faxes.
    Fax,
    /// Mensajes de texto con los pacientes.
    Texting,
    /// La agenda de citas.
    Appointments,
}

/// Qué se enciende y qué se apaga al pasar de unas partes a otras.
pub fn switched(before: &BTreeSet<Module>, after: &BTreeSet<Module>) -> (Vec<Module>, Vec<Module>) {
    (
        after.difference(before).copied().collect(),
        before.difference(after).copied().collect(),
    )
}

pub async fn load(
    connection: &mut PgConnection,
    location_id: Uuid,
) -> sqlx::Result<BTreeSet<Module>> {
    let modules: Vec<Module> =
        sqlx::query_scalar("SELECT module FROM location_modules WHERE location_id = $1")
            .bind(location_id)
            .fetch_all(connection)
            .await?;
    Ok(modules.into_iter().collect())
}

pub async fn save(
    tx: &mut PgConnection,
    location_id: Uuid,
    modules: &BTreeSet<Module>,
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM location_modules WHERE location_id = $1")
        .bind(location_id)
        .execute(&mut *tx)
        .await?;
    for module in modules {
        sqlx::query("INSERT INTO location_modules (location_id, module) VALUES ($1, $2)")
            .bind(location_id)
            .bind(module)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_cuenta_como_cambio_lo_que_se_enciende_o_se_apaga() {
        let none = BTreeSet::new();
        let texting = BTreeSet::from([Module::Texting]);
        assert_eq!(switched(&none, &texting), (vec![Module::Texting], vec![]));
        assert_eq!(switched(&texting, &none), (vec![], vec![Module::Texting]));
        assert_eq!(switched(&texting, &texting), (vec![], vec![]));
    }
}
