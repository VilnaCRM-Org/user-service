<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver\RateLimit;

use App\Shared\Application\Converter\JwtTokenConverterInterface;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitClientIdentityResolver;
use App\Shared\Application\Resolver\RateLimit\ApiRateLimitGraphQlResolver;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\HttpFoundation\Request;

final class ApiRateLimitGraphQlResolverAccountLimitersTest extends
    ApiRateLimitGraphQlResolverTestCase
{
    #[DataProvider('ipLimitedMutationProvider')]
    public function testPublicAccountMutationsAreThrottledPerIp(
        string $mutation,
        string $limiter
    ): void {
        $clientIp = $this->faker->ipv4();
        $request = $this->createGraphQlMutationRequest(
            sprintf('mutation { %s(input: {}) { id } }', $mutation),
            [],
            $clientIp
        );

        self::assertSame(
            [['name' => $limiter, 'key' => 'ip:' . $clientIp]],
            $this->createGraphQlResolver()->resolve($request)
        );
    }

    /**
     * @return iterable<string, array{string, string}>
     */
    public static function ipLimitedMutationProvider(): iterable
    {
        yield 'confirmUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_CONFIRM_USER,
            'email_confirmation',
        ];
        yield 'requestPasswordResetUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_REQUEST_PASSWORD_RESET,
            'password_reset_ip',
        ];
    }

    #[DataProvider('userLimitedMutationProvider')]
    public function testAuthenticatedAccountMutationsAreThrottledPerUser(
        string $mutation,
        string $limiter
    ): void {
        $subject = $this->faker->uuid();
        $request = $this->createAuthenticatedRequest($mutation);

        self::assertSame(
            [['name' => $limiter, 'key' => 'user:' . $subject]],
            $this->createGraphQlResolver($this->createSubjectResolver($subject))
                ->resolve($request)
        );
    }

    #[DataProvider('userLimitedMutationProvider')]
    public function testAuthenticatedAccountMutationsWithoutTokenAddNoTarget(
        string $mutation
    ): void {
        $request = $this->createGraphQlMutationRequest(
            sprintf('mutation { %s(input: {}) { id } }', $mutation)
        );

        self::assertSame([], $this->createGraphQlResolver()->resolve($request));
    }

    /**
     * @return iterable<string, array{string, string}>
     */
    public static function userLimitedMutationProvider(): iterable
    {
        yield 'deleteUser' => [ApiRateLimitGraphQlResolver::MUTATION_DELETE_USER, 'user_delete'];
        yield 'setupTwoFactorUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_SETUP_TWO_FACTOR,
            'twofa_setup',
        ];
        yield 'confirmTwoFactorUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_CONFIRM_TWO_FACTOR,
            'twofa_confirm',
        ];
        yield 'disableTwoFactorUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_DISABLE_TWO_FACTOR,
            'twofa_disable',
        ];
        yield 'regenerateRecoveryCodesUser' => [
            ApiRateLimitGraphQlResolver::MUTATION_REGENERATE_RECOVERY_CODES,
            'recovery_codes',
        ];
    }

    public function testAliasedDeleteUserCallsEachConsumeTheirOwnTarget(): void
    {
        $subject = $this->faker->uuid();
        $request = $this->createGraphQlMutationRequest(
            implode('', [
                'mutation { a: deleteUser(input: {id: "/api/users/x"}) { id }',
                ' b: deleteUser(input: {id: "/api/users/y"}) { id } }',
            ])
        );
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        $target = ['name' => 'user_delete', 'key' => 'user:' . $subject];

        self::assertSame(
            [$target, $target],
            $this->createGraphQlResolver($this->createSubjectResolver($subject))
                ->resolve($request)
        );
    }

    public function testResendEmailWithIriIdThrottlesByIpAndTargetUser(): void
    {
        $clientIp = $this->faker->ipv4();
        $userId = $this->faker->uuid();

        self::assertSame(
            $this->resendTargets($clientIp, $userId),
            $this->resolveResend(['id' => '/api/users/' . $userId], $clientIp)
        );
    }

    public function testResendEmailWithBareIdThrottlesByIpAndTargetUser(): void
    {
        $clientIp = $this->faker->ipv4();
        $userId = $this->faker->uuid();

        self::assertSame(
            $this->resendTargets($clientIp, $userId),
            $this->resolveResend(['id' => $userId], $clientIp)
        );
    }

    public function testResendEmailDecodesPercentEncodedIri(): void
    {
        $clientIp = $this->faker->ipv4();
        $userId = $this->faker->uuid();
        $encodedId = '%' . bin2hex($userId[0]) . substr($userId, 1);

        self::assertSame(
            $this->resendTargets($clientIp, $userId),
            $this->resolveResend(['id' => '/api/users/' . $encodedId], $clientIp)
        );
    }

    #[DataProvider('decoratedIriProvider')]
    public function testResendEmailIgnoresQueryAndFragmentOfIri(string $suffix): void
    {
        $clientIp = $this->faker->ipv4();
        $userId = $this->faker->uuid();

        self::assertSame(
            $this->resendTargets($clientIp, $userId),
            $this->resolveResend(['id' => '/api/users/' . $userId . $suffix], $clientIp)
        );
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function decoratedIriProvider(): iterable
    {
        yield 'query string' => ['?a=1'];
        yield 'fragment' => ['#x'];
        yield 'query string and fragment' => ['?a=1#x'];
        yield 'fragment with slash' => ['#/api/users/other'];
    }

    #[DataProvider('missingIdProvider')]
    public function testResendEmailWithoutUsableIdOnlyThrottlesByIp(string|int|null $id): void
    {
        $clientIp = $this->faker->ipv4();
        $input = $id === null ? [] : ['id' => $id];

        self::assertSame(
            [['name' => 'resend_confirmation', 'key' => 'ip:' . $clientIp]],
            $this->resolveResend($input, $clientIp)
        );
    }

    /**
     * @return iterable<string, array{string|int|null}>
     */
    public static function missingIdProvider(): iterable
    {
        yield 'missing' => [null];
        yield 'empty' => [''];
        yield 'not a string' => [123];
        yield 'trailing slash' => ['/api/users/'];
    }

    /**
     * @param array<string, string|int> $input
     *
     * @return list<array{name: string, key: string}>
     */
    private function resolveResend(array $input, string $clientIp): array
    {
        $request = $this->createGraphQlMutationRequest(
            'mutation($input: resendEmailToUserInput!) { resendEmailToUser(input: $input) { id } }',
            ['input' => $input],
            $clientIp
        );

        return $this->createGraphQlResolver()->resolve($request);
    }

    /**
     * @return list<array{name: string, key: string}>
     */
    private function resendTargets(string $clientIp, string $userId): array
    {
        return [
            ['name' => 'resend_confirmation', 'key' => 'ip:' . $clientIp],
            ['name' => 'resend_confirmation_target', 'key' => 'user:' . $userId],
        ];
    }

    private function createAuthenticatedRequest(string $mutation): Request
    {
        $request = $this->createGraphQlMutationRequest(
            sprintf('mutation { %s(input: {}) { id } }', $mutation)
        );
        $request->headers->set('Authorization', 'Bearer ' . $this->faker->sha256());

        return $request;
    }

    private function createSubjectResolver(
        string $subject
    ): ApiRateLimitClientIdentityResolver {
        $jwtConverter = $this->createMock(JwtTokenConverterInterface::class);
        $jwtConverter->method('decode')
            ->willReturn($this->buildValidPayload(['sub' => $subject]));

        return $this->createClientIdentityResolver($jwtConverter);
    }
}
