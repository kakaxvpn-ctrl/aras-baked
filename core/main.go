// C ABI over AndroidLibXrayLite for the Rust app. Built with
// `go build -buildmode=c-shared -o libaras_core.so`.
// All returned *C.char must be freed with aras_free.
package main

/*
#include <stdlib.h>
*/
import "C"

import (
	"sync"
	"unsafe"

	libv2ray "github.com/2dust/AndroidLibXrayLite"
)

type cb struct{}

func (cb) Startup() int                  { return 0 }
func (cb) Shutdown() int                 { return 0 }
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

func main() {}
