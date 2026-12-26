// tiny_http 0.12
use tiny_http::{Response, Server};

fn main() {
    let server = Server::http("127.0.0.1:0").unwrap();
    println!("{}", server.server_addr().to_ip().unwrap().port());
    for request in server.incoming_requests() {
        let size = match request.url() {
            "/small" => 32,
            "/large" => 8388608,
            "/stop" => {
                request.respond(Response::from_string("ok")).unwrap();
                break;
            }
            _ => panic!("unexpected request"),
        };
        request
            .respond(Response::from_data(vec![65; size]))
            .unwrap();
    }
}
