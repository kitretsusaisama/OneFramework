use adapters::database::{
    DialectId, Model, OrderDirection, ParameterizedQueryBuilder, SqlParam,
};

#[allow(dead_code)]
struct UserEntity {
    pub id: i64,
    pub tenant_id: String,
    pub email: String,
    pub is_active: bool,
}

impl Model for UserEntity {
    type PrimaryKey = i64;
    const TABLE_NAME: &'static str = "users";

    fn primary_key(&self) -> Self::PrimaryKey {
        self.id
    }
}

#[test]
fn test_parameterized_query_builder_with_tenant_isolation() {
    let query = ParameterizedQueryBuilder::for_model::<UserEntity>()
        .select(&["id", "email", "is_active"])
        .where_tenant("tenant-emea-99")
        .where_eq("is_active", true)
        .where_eq("email", "admin@enterprise.corp")
        .order_by("created_at", OrderDirection::Desc)
        .limit(25)
        .offset(50)
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT id, email, is_active FROM users WHERE tenant_id = $1 AND is_active = $2 AND email = $3 ORDER BY created_at DESC LIMIT 25 OFFSET 50"
    );

    assert_eq!(
        query.params,
        vec![
            SqlParam::String("tenant-emea-99".into()),
            SqlParam::Bool(true),
            SqlParam::String("admin@enterprise.corp".into()),
        ]
    );
}

#[test]
fn test_mysql_dialect_placeholder_rendering() {
    let query = ParameterizedQueryBuilder::for_model::<UserEntity>()
        .with_dialect(DialectId::MySql)
        .select(&["id", "email"])
        .where_tenant("tenant-apac-01")
        .where_eq("is_active", false)
        .limit(10)
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT id, email FROM users WHERE tenant_id = ? AND is_active = ? LIMIT 10"
    );

    assert_eq!(
        query.params,
        vec![
            SqlParam::String("tenant-apac-01".into()),
            SqlParam::Bool(false),
        ]
    );
}

#[test]
fn test_query_builder_without_where_clauses() {
    let query = ParameterizedQueryBuilder::from_table("system_health")
        .select(&["status", "uptime_seconds"])
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT status, uptime_seconds FROM system_health"
    );
    assert!(query.params.is_empty());
}

#[test]
fn test_joins_and_grouping() {
    let query = ParameterizedQueryBuilder::from_table("orders")
        .select(&["orders.id", "users.name", "orders.total"])
        .join("users", "orders.user_id", "users.id")
        .where_tenant("tenant-100")
        .group_by(&["orders.id", "users.name"])
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT orders.id, users.name, orders.total FROM orders INNER JOIN users ON orders.user_id = users.id WHERE tenant_id = $1 GROUP BY orders.id, users.name"
    );
    assert_eq!(query.params, vec![SqlParam::String("tenant-100".into())]);
}

#[test]
fn test_insert_and_delete_with_tenant() {
    let insert_query = ParameterizedQueryBuilder::for_model::<UserEntity>()
        .where_tenant("tenant-insert-test")
        .build_insert(
            &["email", "is_active", "score"],
            &[
                SqlParam::String("user@domain.com".into()),
                SqlParam::Bool(true),
                SqlParam::Float(98.5),
            ],
        );

    assert_eq!(
        insert_query.sql,
        "INSERT INTO users (tenant_id, email, is_active, score) VALUES ($1, $2, $3, $4)"
    );
    assert_eq!(
        insert_query.params,
        vec![
            SqlParam::String("tenant-insert-test".into()),
            SqlParam::String("user@domain.com".into()),
            SqlParam::Bool(true),
            SqlParam::Float(98.5),
        ]
    );

    let delete_query = ParameterizedQueryBuilder::for_model::<UserEntity>()
        .where_tenant("tenant-delete-test")
        .where_eq("is_active", false)
        .build_delete();

    assert_eq!(
        delete_query.sql,
        "DELETE FROM users WHERE tenant_id = $1 AND is_active = $2"
    );
    assert_eq!(
        delete_query.params,
        vec![
            SqlParam::String("tenant-delete-test".into()),
            SqlParam::Bool(false),
        ]
    );
}
