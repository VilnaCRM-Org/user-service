<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\EventListener;

use App\OAuth\Application\EventListener\OAuthExceptionListener;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\Tests\Unit\UnitTestCase;
use Psr\Log\LoggerInterface;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final class OAuthExceptionListenerLinkingTest extends UnitTestCase
{
    public function testUnlinkedProviderSignInReturns409WithStableCode(): void
    {
        $event = $this->handle(
            new SocialIdentityUnlinkedException(),
            '/api/auth/social/github/callback'
        );

        $body = $this->assertConflict($event);
        $this->assertSame('social_identity_unlinked', $body['error_code']);
        $this->assertSame(
            strtolower(SocialIdentityUnlinkedException::ERROR_CODE),
            $body['error_code']
        );
        $this->assertSame(
            'This provider account was unlinked. Sign in another way to link it again.',
            $body['detail']
        );
    }

    public function testStartingALinkForALinkedProviderReturns409WithStableCode(): void
    {
        $event = $this->handle(
            new ProviderAlreadyLinkedException(),
            '/api/social-identities/github/link'
        );

        $body = $this->assertConflict($event);
        $this->assertSame('provider_already_linked', $body['error_code']);
        $this->assertSame(
            strtolower(ProviderAlreadyLinkedException::ERROR_CODE),
            $body['error_code']
        );
        $this->assertSame('This provider is already linked to your account.', $body['detail']);
    }

    private function handle(\Throwable $exception, string $path): ExceptionEvent
    {
        $listener = new OAuthExceptionListener($this->createMock(LoggerInterface::class));
        $event = new ExceptionEvent(
            $this->createMock(HttpKernelInterface::class),
            Request::create($path),
            HttpKernelInterface::MAIN_REQUEST,
            $exception,
        );

        $listener($event);

        return $event;
    }

    /**
     * @return array<string, int|string>
     */
    private function assertConflict(ExceptionEvent $event): array
    {
        $response = $event->getResponse();
        $this->assertNotNull($response);
        $this->assertSame(Response::HTTP_CONFLICT, $response->getStatusCode());
        $this->assertSame(
            'application/problem+json',
            $response->headers->get('Content-Type')
        );

        $body = json_decode((string) $response->getContent(), true, 512, JSON_THROW_ON_ERROR);
        $this->assertSame(409, $body['status']);
        $this->assertSame('/errors/409', $body['type']);

        return $body;
    }
}
