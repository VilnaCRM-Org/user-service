<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\EventListener;

use App\Shared\Application\EventListener\SecurityHeadersResponseListener;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ResponseEvent;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final class SecurityHeadersResponseListenerCacheableRouteTest extends UnitTestCase
{
    public function testAvatarRouteKeepsItsOwnCacheHeaders(): void
    {
        $response = new Response('img', 200, [
            'Cache-Control' => 'public, max-age=31536000, immutable',
            'ETag' => '"abc"',
        ]);

        $this->dispatch('user_avatar_serve', $response);

        $this->assertStringContainsString('immutable', $this->cacheControl($response));
        $this->assertTrue($response->headers->has('ETag'));
    }

    public function testAvatarRouteStillGetsTheSecurityHeaders(): void
    {
        $response = new Response('img');
        $response->headers->set('Server', 'nginx');

        $this->dispatch('user_avatar_serve', $response);

        $this->assertSame('nosniff', $response->headers->get('X-Content-Type-Options'));
        $this->assertSame(
            "default-src 'none'; frame-ancestors 'none'",
            $response->headers->get('Content-Security-Policy')
        );
        $this->assertFalse($response->headers->has('Server'));
    }

    public function testAvatarErrorResponsesAreNeverCached(): void
    {
        $response = new Response('missing', 404, ['Cache-Control' => 'public, max-age=31536000']);

        $this->dispatch('user_avatar_serve', $response);

        $this->assertStringContainsString('no-store', $this->cacheControl($response));
    }

    public function testOtherRoutesAreStillNoStore(): void
    {
        $response = new Response('{}', 200, ['Cache-Control' => 'public, max-age=60']);

        $this->dispatch('api_users_get_collection', $response);

        $this->assertStringContainsString('no-store', $this->cacheControl($response));
    }

    public function testRequestsWithoutARouteAreStillNoStore(): void
    {
        $response = new Response('{}');

        $this->dispatch(null, $response);

        $this->assertStringContainsString('no-store', $this->cacheControl($response));
    }

    private function cacheControl(Response $response): string
    {
        return (string) $response->headers->get('Cache-Control');
    }

    private function dispatch(?string $route, Response $response): void
    {
        $request = Request::create('/api/avatars/k.webp');
        if ($route !== null) {
            $request->attributes->set('_route', $route);
        }

        (new SecurityHeadersResponseListener())(new ResponseEvent(
            $this->createMock(HttpKernelInterface::class),
            $request,
            HttpKernelInterface::MAIN_REQUEST,
            $response
        ));
    }
}
