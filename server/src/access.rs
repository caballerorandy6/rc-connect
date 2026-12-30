//! Reglas de permisos. Todo lo que no se permite aquí queda denegado.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Role {
    Owner,
    Supervisor,
    Reception,
    Marketing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Nombre, teléfono y notas.
    SeeContacts,
    SeePayments,
    /// Resultados sumados por campaña, sin identidad.
    SeeCampaigns,
    HearRecordings,
    SeeRecordingLog,
    /// Horario y menú del teléfono.
    ManageClinic,
    /// Qué partes de la aplicación usa cada clínica.
    ManageModules,
    /// Crear cuentas y dar o quitar permisos.
    ManagePeople,
}

/// Un rol de una persona en una sede, o en toda la empresa si no hay sede.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct Grant {
    pub organization_id: Uuid,
    pub location_id: Option<Uuid>,
    pub role: Role,
    pub can_hear_recordings: bool,
}

impl Grant {
    pub fn covers(&self, organization_id: Uuid, location_id: Uuid) -> bool {
        self.organization_id == organization_id
            && self.location_id.is_none_or(|own| own == location_id)
    }

    pub fn allows(&self, permission: Permission) -> bool {
        match permission {
            Permission::SeeContacts => self.role != Role::Marketing,
            Permission::HearRecordings => self.role != Role::Marketing && self.can_hear_recordings,
            Permission::ManageClinic => matches!(self.role, Role::Owner | Role::Supervisor),
            Permission::SeeCampaigns => matches!(self.role, Role::Owner | Role::Marketing),
            Permission::SeePayments
            | Permission::SeeRecordingLog
            | Permission::ManageModules
            | Permission::ManagePeople => self.role == Role::Owner,
        }
    }
}

/// Dónde vale un permiso, en dos listas paralelas para usarlas en SQL.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub organizations: Vec<Uuid>,
    pub locations: Vec<Option<Uuid>>,
}

impl Scope {
    pub fn of(grants: &[Grant], permission: Permission) -> Self {
        let (organizations, locations) = grants
            .iter()
            .filter(|grant| grant.allows(permission))
            .map(|grant| (grant.organization_id, grant.location_id))
            .unzip();
        Self {
            organizations,
            locations,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.organizations.is_empty()
    }
}

/// Supervisión y dirección pueden soltar o corregir el trabajo de otras personas.
pub fn manages(roles: &[Role]) -> bool {
    roles.contains(&Role::Supervisor) || roles.contains(&Role::Owner)
}

#[cfg(test)]
mod tests {
    use super::{Permission::*, Role::*, *};

    const ALL: [Permission; 8] = [
        SeeContacts,
        SeePayments,
        SeeCampaigns,
        HearRecordings,
        SeeRecordingLog,
        ManageClinic,
        ManageModules,
        ManagePeople,
    ];

    fn grant(role: Role, location: Option<u128>, can_hear_recordings: bool) -> Grant {
        Grant {
            organization_id: Uuid::from_u128(1),
            location_id: location.map(Uuid::from_u128),
            role,
            can_hear_recordings,
        }
    }

    fn allowed(role: Role, can_hear_recordings: bool) -> Vec<Permission> {
        let grant = grant(role, None, can_hear_recordings);
        ALL.into_iter().filter(|p| grant.allows(*p)).collect()
    }

    #[test]
    fn cada_rol_tiene_solo_sus_permisos() {
        assert_eq!(
            allowed(Owner, false),
            [
                SeeContacts,
                SeePayments,
                SeeCampaigns,
                SeeRecordingLog,
                ManageClinic,
                ManageModules,
                ManagePeople
            ]
        );
        assert_eq!(allowed(Supervisor, false), [SeeContacts, ManageClinic]);
        assert_eq!(allowed(Reception, false), [SeeContacts]);
        assert_eq!(allowed(Marketing, false), [SeeCampaigns]);
    }

    #[test]
    fn escuchar_es_un_permiso_aparte_que_marketing_nunca_tiene() {
        for role in [Owner, Supervisor, Reception] {
            assert!(allowed(role, true).contains(&HearRecordings));
            assert!(!allowed(role, false).contains(&HearRecordings));
        }
        assert_eq!(allowed(Marketing, true), [SeeCampaigns]);
    }

    #[test]
    fn el_alcance_reune_solo_las_sedes_donde_vale_el_permiso() {
        let grants = [
            grant(Reception, Some(10), false),
            grant(Marketing, Some(11), false),
        ];
        assert_eq!(
            Scope::of(&grants, SeeContacts).locations,
            [Some(Uuid::from_u128(10))]
        );
        assert_eq!(
            Scope::of(&grants, SeeCampaigns).locations,
            [Some(Uuid::from_u128(11))]
        );
        assert!(Scope::of(&grants, SeePayments).is_empty());
        assert!(Scope::of(&[], SeeContacts).is_empty());
    }

    #[test]
    fn un_rol_cubre_su_sede_o_toda_su_empresa() {
        let id = Uuid::from_u128;
        assert!(grant(Reception, Some(10), false).covers(id(1), id(10)));
        assert!(!grant(Reception, Some(10), false).covers(id(1), id(11)));
        assert!(grant(Owner, None, false).covers(id(1), id(11)));
        assert!(!grant(Owner, None, false).covers(id(2), id(11)));
    }
}
