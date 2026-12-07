// C ABI over AndroidLibXrayLite for the Rust app. CI copies this directory into the bindings checkout
// and builds it with `go build -buildmode=c-shared -o libaras_core.so ./cabi`.
// All returned *C.char must be freed with aras_free.
package main

/*
#include <stdlib.h>
*/
import "C"

import (
	"fmt"
	"io"
	"net/http"
	"net/url"
	"sync"
	"time"
	"unsafe"

	libv2ray "github.com/2dust/AndroidLibXrayLite"
)

type cb struct{}

func (cb) Startup() int                 { return 0 }
func (cb) Shutdown() int                { return 0 }
func (cb) OnEmitStatus(int, string) int { return 0 }

var (
	mu   sync.Mutex
	ctrl *libv2ray.CoreController
)

func errStr(err error) *C.char {
	if err == nil {
		return nil
	}
	return C.CString(err.Error())
}

//export aras_free
func aras_free(p *C.char) { C.free(unsafe.Pointer(p)) }

//export aras_version
func aras_version() *C.char { return C.CString(libv2ray.CheckVersionX()) }

//export aras_init
func aras_init(assetDir, key *C.char) {
	libv2ray.InitCoreEnv(C.GoString(assetDir), C.GoString(key))
}

// aras_start: returns NULL on success, else an error message.
//
//export aras_start
func aras_start(config *C.char, tunFd C.int) *C.char {
	mu.Lock()
	defer mu.Unlock()
	if ctrl != nil {
		_ = ctrl.StopLoop()
	}
	ctrl = libv2ray.NewCoreController(cb{})
	if err := ctrl.StartLoop(C.GoString(config), int32(tunFd)); err != nil {
		ctrl = nil
		return errStr(err)
	}
	return nil
}

//export aras_stop
func aras_stop() *C.char {
	mu.Lock()
	defer mu.Unlock()
	if ctrl == nil {
		return nil
	}
	err := ctrl.StopLoop()
	ctrl = nil
	return errStr(err)
}

// aras_stats: "tag,direction,bytes;..." and resets counters.
//
//export aras_stats
func aras_stats() *C.char {
	mu.Lock()
	c := ctrl
	mu.Unlock()
	if c == nil {
		return C.CString("")
	}
	return C.CString(c.QueryAllOutboundTrafficStats())
}

// aras_ping: delay in ms through a standalone outbound config, -1 on failure.
//
//export aras_ping
func aras_ping(config, url *C.char) C.longlong {
	d, err := libv2ray.MeasureOutboundDelay(C.GoString(config), C.GoString(url))
	if err != nil {
		return -1
	}
	return C.longlong(d)
}

// aras_http_get: "ok:<body>" or "err:<message>". socksPort > 0 sends the request through the local SOCKS proxy.
//
//export aras_http_get
func aras_http_get(u *C.char, socksPort C.int) *C.char {
	tr := &http.Transport{}
	if socksPort > 0 {
		pu, _ := url.Parse(fmt.Sprintf("socks5h://127.0.0.1:%d", int(socksPort)))
		tr.Proxy = http.ProxyURL(pu)
	}
	cl := &http.Client{Timeout: 20 * time.Second, Transport: tr}
	req, err := http.NewRequest("GET", C.GoString(u), nil)
	if err != nil {
		return C.CString("err:" + err.Error())
	}
	req.Header.Set("User-Agent", "Aras/1.0")
	resp, err := cl.Do(req)
	if err != nil {
		return C.CString("err:" + err.Error())
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return C.CString(fmt.Sprintf("err:HTTP %d", resp.StatusCode))
	}
	b, err := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
	if err != nil {
		return C.CString("err:" + err.Error())
	}
	return C.CString("ok:" + string(b))
}

func main() {}
