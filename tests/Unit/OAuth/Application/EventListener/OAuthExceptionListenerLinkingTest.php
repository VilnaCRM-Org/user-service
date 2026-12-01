<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\EventListener;

use App\OAuth\Application\EventListener\OAuthExceptionListener;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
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
        $this->assertConflictWithStableCode(
            new SocialIdentityUnlinkedException(),
            '/api/auth/social/github/callback',
            ['social_identity_unlinked', SocialIdentityUnlinkedException::ERROR_CODE],
            'This provider account was unlinked. Sign in another way to link it again.'
        );
    }

    public function testStartingALinkForALinkedProviderReturns409WithStableCode(): void
    {
        $this->assertConflictWithStableCode(
            new ProviderAlreadyLinkedException(),
            '/api/social-identities/github/link',
            ['provider_already_linked', ProviderAlreadyLinkedException::ERROR_CODE],
            'This provider is already linked to your account.'
        );
    }

    public function testASignInThatLosesTheProviderAccountRaceReturns409WithStableCode(): void
    {
        $this->assertConflictWithStableCode(
            new ProviderAccountAlreadyLinkedException(),
            '/api/auth/social/github/callback',
            [
                'provider_account_already_linked',
                ProviderAccountAlreadyLinkedException::ERROR_CODE,
            ],
            'This provider account is already linked to another user.'
        );
    }

    /**
     * @param array{string, string} $codes the expected code and the exception's ERROR_CODE
     */
    private function assertConflictWithStableCode(
        \Throwable $exception,
        string $path,
        array $codes,
        string $detail
    ): void {
        $body = $this->assertConflict($this->handle($exception, $path));

        $this->assertSame($codes[0], $body['error_code']);
        $this->assertSame(strtolower($codes[1]), $body['error_code']);
        $this->assertSame($detail, $body['detail']);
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
