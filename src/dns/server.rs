use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::RwLock;
use hickory_proto::op::{Message, MessageType, OpCode, ResponseCode};
use hickory_proto::rr::{Name, Record, RecordType, RData};
use hickory_proto::rr::rdata::{A, AAAA};
use hickory_proto::serialize::binary::{BinDecodable, BinEncodable};

#[derive(Debug, Clone)]
pub struct DnsConfig {
    pub listen_addr: SocketAddr,
    pub upstream_dns: SocketAddr,
    pub ttl: u32,
}

impl Default for DnsConfig {
    fn default() -> Self {
        Self {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), 53),
            upstream_dns: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 53),
            ttl: 300,
        }
    }
}

pub struct DnsServer {
    config: DnsConfig,
    mappings: Arc<RwLock<HashMap<String, u16>>>,
}

impl DnsServer {
    pub fn new(config: DnsConfig) -> Self {
        Self {
            config,
            mappings: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn with_mappings(config: DnsConfig, mappings: HashMap<String, u16>) -> Self {
        Self {
            config,
            mappings: Arc::new(RwLock::new(mappings)),
        }
    }

    pub async fn update_mappings(&self, mappings: HashMap<String, u16>) {
        let mut lock = self.mappings.write().await;
        *lock = mappings;
    }

    pub async fn run(&self) -> anyhow::Result<()> {
        let socket = UdpSocket::bind(&self.config.listen_addr).await?;
        tracing::info!("DNS server listening on {}", self.config.listen_addr);

        let socket = Arc::new(socket);
        let mut buf = [0u8; 512];

        loop {
            let (len, src) = socket.recv_from(&mut buf).await?;
            
            let socket_clone = socket.clone();
            let mappings_clone = self.mappings.clone();
            let config_clone = self.config.clone();
            
            tokio::spawn(async move {
                if let Err(e) = handle_dns_request(
                    &socket_clone,
                    &buf[..len],
                    src,
                    &mappings_clone,
                    &config_clone,
                ).await {
                    tracing::error!("Error handling DNS request: {}", e);
                }
            });
        }
    }
}

async fn handle_dns_request(
    socket: &UdpSocket,
    data: &[u8],
    src: SocketAddr,
    mappings: &RwLock<HashMap<String, u16>>,
    config: &DnsConfig,
) -> anyhow::Result<()> {
    let request = match Message::from_bytes(data) {
        Ok(msg) => msg,
        Err(_) => return Ok(()),
    };

    if request.message_type() != MessageType::Query || request.op_code() != OpCode::Query {
        let response = create_error_response(&request, ResponseCode::NotImp);
        send_response(socket, &response, src).await?;
        return Ok(());
    }

    let queries = request.queries();
    if queries.is_empty() {
        let response = create_error_response(&request, ResponseCode::FormErr);
        send_response(socket, &response, src).await?;
        return Ok(());
    }

    let query = &queries[0];
    let qname = query.name().to_lowercase().to_string();
    let qtype = query.query_type();

    if is_cli_domain(&qname) {
        let response = handle_cli_domain(&request, &qname, qtype, mappings, config).await?;
        send_response(socket, &response, src).await?;
    } else {
        let response = forward_query(data, &config.upstream_dns).await?;
        socket.send_to(&response, src).await?;
    }

    Ok(())
}

fn is_cli_domain(domain: &str) -> bool {
    let domain = domain.trim_end_matches('.');
    domain.ends_with(".cli") || domain == "cli"
}

async fn handle_cli_domain(
    request: &Message,
    qname: &str,
    qtype: RecordType,
    mappings: &RwLock<HashMap<String, u16>>,
    config: &DnsConfig,
) -> anyhow::Result<Message> {
    let qname_lower = qname.trim_end_matches('.').to_lowercase();
    
    let has_mapping = {
        let lock = mappings.read().await;
        lock.contains_key(&qname_lower)
    };

    let mut response = Message::new();
    response.set_id(request.id());
    response.set_message_type(MessageType::Response);
    response.set_op_code(OpCode::Query);
    response.set_authoritative(true);
    response.set_recursion_desired(request.recursion_desired());
    response.set_recursion_available(true);

    for query in request.queries() {
        response.add_query(query.clone());
    }

    if !has_mapping {
        response.set_response_code(ResponseCode::NXDomain);
        return Ok(response);
    }

    let name = Name::from_str_relaxed(qname)?;
    let ttl = config.ttl;

    match qtype {
        RecordType::A => {
            let record = Record::from_rdata(
                name.clone(),
                ttl,
                RData::A(A(Ipv4Addr::new(127, 0, 0, 1))),
            );
            response.add_answer(record);
        }
        RecordType::AAAA => {
            let record = Record::from_rdata(
                name.clone(),
                ttl,
                RData::AAAA(AAAA(Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 1))),
            );
            response.add_answer(record);
        }
        RecordType::ANY => {
            let a_record = Record::from_rdata(
                name.clone(),
                ttl,
                RData::A(A(Ipv4Addr::new(127, 0, 0, 1))),
            );
            response.add_answer(a_record);

            let aaaa_record = Record::from_rdata(
                name.clone(),
                ttl,
                RData::AAAA(AAAA(Ipv6Addr::new(0, 0, 0, 0, 0, 0, 0, 1))),
            );
            response.add_answer(aaaa_record);
        }
        _ => {
            response.set_response_code(ResponseCode::NoError);
        }
    }

    response.set_response_code(ResponseCode::NoError);
    Ok(response)
}

async fn forward_query(data: &[u8], upstream: &SocketAddr) -> anyhow::Result<Vec<u8>> {
    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    socket.send_to(data, upstream).await?;

    let mut buf = [0u8; 512];
    let (len, _) = tokio::time::timeout(
        tokio::time::Duration::from_secs(5),
        socket.recv_from(&mut buf),
    ).await??;

    Ok(buf[..len].to_vec())
}

fn create_error_response(request: &Message, code: ResponseCode) -> Message {
    let mut response = Message::new();
    response.set_id(request.id());
    response.set_message_type(MessageType::Response);
    response.set_op_code(request.op_code());
    response.set_response_code(code);
    response
}

async fn send_response(socket: &UdpSocket, response: &Message, dest: SocketAddr) -> anyhow::Result<()> {
    let bytes = response.to_bytes()?;
    socket.send_to(&bytes, dest).await?;
    Ok(())
}

trait NameExt {
    fn to_lowercase(&self) -> String;
}

impl NameExt for Name {
    fn to_lowercase(&self) -> String {
        self.to_string().to_lowercase()
    }
}
